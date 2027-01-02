# src-tauri

Moth's Rust/Tauri core (docs/archive/MOTH_SPEC.md). Phase 0 scaffolded the window; Phase 1
added the SQLite data layer and a one-time migration off the Python app's
`files/data/*.json`; Phase 2 ported `planner.py`/`stats.py`'s pacing and
stats math; Phase 3 replaced `app.py`'s HTTP routes with `#[tauri::command]`
functions and rewired the four web pages from `fetch('/api/...')` to
`invoke()`; Phase 4 ported `watch.py`'s session tracker to `sysinfo` and
added Lutris/Heroic launcher discovery; Phase 5 ports `fetch.py` in full
(Steam/GOG/Epic, genres/prices, achievements, art caching, profile
identity, currency rates, and HLTB). See
`docs/archive/MOTH_SPEC.md` for the full phase plan and the root `README.md`
for the appid namespace convention (bare numeric = Steam, `gog:`/`epic:` =
those stores, `local:` = no cloud connector), which every `appid`
column/field here holds as-is.

## Layout

- `migrations/schema.sql` — the base SQLite schema, applied once to a fresh
  database by `db::open`.
- `src/db.rs` — opens the database and brings it up to date on every open
  (`ensure_column` additions, then `schema_v20::migrate`).
- `src/schema_v20.rs` — the v20 migration: exports and drops the removed
  features' data, adds the v20 tables. See "v20 migration".
- `src/undo.rs` — the in-memory undo store behind every undo toast. See
  "Undo".
- `src/json_io.rs` — JSON-file read/write helpers.
- `src/connectors/` — one file per experimental store, each a `SourceConnector`
  (connect, sync) listed in `registry()`; the lock, claims and backoff stay in
  `unofficial_connectors/` (`locks.rs`, `pass.rs`). A new store is a `Spec` row in `moth-core`
  plus a file here plus its id in `connector_off_key`, `secrets::KEPT_IN_KEYCHAIN`
  (`<id>_auth.json`) and `delete_all::is_moth_entry`; a `delete_all` test walks
  `Connector::all()` over those lists. Token calls (PSN, Nintendo, GOG, Epic
  sign-in and refresh) use clients that never follow a redirect, so a
  credential cannot be forwarded to another host; a 3xx counts as a failed call.
- **`../moth-core/`** (moved out of `src/` in `MOTH_V20_SPEC.md` Phase 1) —
  the pure modules `domain.rs`, `dateutil.rs`, `numeric.rs`, `planner.rs`,
  `stats.rs`, now their own crate so mobile/TV/console builds can reuse them
  (it must build for `wasm32-unknown-unknown`; CI checks it). Its only
  dependencies are `chrono` (no `clock` feature — "today" is always an
  argument) and `serde`. `lib.rs` re-exports them as `crate::planner`,
  `crate::stats`, ... so every existing call site is unchanged. Run its
  tests with `cargo test --manifest-path moth-core/Cargo.toml`. What each
  module holds:
  - `domain.rs` — plain data structs (`Session`, `Game`, `Snapshot`, ...)
    shared between `planner.rs` and `stats.rs`, mirroring the loosely-typed
    dicts `planner.py`/`stats.py` pass around.
  - `dateutil.rs` — ISO datetime/date parsing shared by both modules.
  - `numeric.rs` — `round()`/`median()` matching Python's semantics (see
    "Rounding parity" below).
  - `planner.rs`, `stats.rs` — the ported pacing/stats math, each with its
    tests in a `#[cfg(test)] mod tests` at the bottom.
  - v20 rules (`MOTH_V20_SPEC.md` Phase 3), one module each, ported from the
    named prototype function and tested against the prototype's numbers:
    `format` (hours/durations/dates the way v20 prints them), `estimate`
    (`paceFactor`/`predict`/`predFor`), `plan` (`planCalc` plus timeline
    ticks), `tonight` (picks), `glow` (`pull`/`glowOf`), `recon`, `devices`
    (`DEFDEV` and the pre-Moth split), `titles` (`titlesOf`, comebacks,
    streaks, month titles), `achievements` (rarity bands), `search`. Where
    one of these differs from the prototype on purpose, the spec's "README
    vs markup" log says why.
- `moth-core/src/prefs.rs` (re-exported as `crate::prefs`) — `Prefs`, the serde-facing shape of every per-user
  preference, separate from `domain.rs` so the pure modules stay
  JSON-agnostic.
- `src/repo/` — SQLite reads/writes: `profile`, `stores` (key buckets, cloud bucket), `prefs`, `library` (owned
  games/snapshots, local games, exe paths, game folders, HLTB times), `sessions` (rows, live state), `settings`,
  `notifications`. `mod.rs` re-exports all of them, so `crate::repo::load_profile` and the like keep working.
- `src/data_io/` — import and export, split by job (`data_io.rs` holds the two outcome types and re-exports every path):
  `picked` (read and write the file the picker returned, with the size cap and display names), `replace` (the
  atomic file replace on a PC), `apply` (an import's plan written to the database, with its undo), `quiet` (the
  restore pause and the work registration around an import), `dispatch` (the `import_file` command: default
  folders, the Open dialog, Playnite covers), `export` (the export text and the `export_file` command).
- `src/backup/` — the Full backup, split by job (`backup.rs` holds the document types and re-exports every path):
  `build` (the database read into a `BackupDoc`, `to_json`, `parse`), `restore` (the `restore` merge and its
  session handling), `steps` (the per-table restore steps and their undo removers), `restore_tests` (round-trip tests).
- `src/library_commands/` — the Library and game-card commands, split by job (`library_commands.rs` holds the shared change/respond helpers, the read views, hide/show again and the typed main time and length choice, and re-exports every path): `fields` (status, up next, pin, due, goal, hours fix, copy ownership), `shelves` (shelves and the bulk bar), `sessions` (store-hours check and Log a session), `add` (Add game); `test_support` is the shared scratch state for tests.
- `src/bridge.rs` — direct JSON-file reads (and one write) for the
  caches Phase 1 deliberately didn't migrate into SQLite (see "Known
  scope gaps"). This is app.py's exact behavior for these files, just
  not backed by a table yet.
- `src/views.rs` — `compute_games` (the `GameCard` list the typed views read), `live_status`
  and `build_watch_status`. The untyped `build_state`/`build_stats`/... builders were removed in
  Phase 11a (see "Phase 11a: legacy removal").
- `src/commands/` — `mod.rs` holds `AppState` and the appid helpers; `store`, `play`, `tonight` and `wishlist` hold the commands by feature (all re-exported, the handler list in `lib.rs` is unchanged). `AppState`, the live-session, store-connect, sync and Tonight commands. The
  old prefs-mutating POST-equivalents (`set_hide`, `edit_session`, `set_aside`, ...) were removed in
  Phase 11a.
- `src/watch/` — the session tracker: `poll` (the loop), `matching` (the `sysinfo` snapshot and which games are
  running), `session` (launched runs, heartbeat, recovery), `chores` (daily and periodic jobs), `handle`
  (`WatchHandle`, `spawn`) and `debug` (snapshot types). The process matchers themselves are
  `moth_core::process_match`. Starts automatically with the app — see "Session watcher" below.
- `src/launcher/` — starting games: `state` (what Moth started), `facts` (install facts and trust), `logs`
  (the last-run log), `follow` (which processes still belong to a started game) and `spawn` (`start`).
  Started entries are matched by their own token, never by the root pid, so a recycled pid cannot mix two games. The
  process scan re-reads the command line and executable every refresh (`UpdateKind::Always`), so a game that re-execs is
  followed. A Proton prefix is named by both its configured path and its resolved path. `WatchHandle::resume` relaunches a
  watcher that ended after a timed-out stop, and the service heals a refused restart in the background.
  In tests, a started entry whose starter has exited and whose tree is dead is dropped by its watcher after the handover
  grace, or sooner by any parallel test that calls `running`, so a test waiting for the starter to exit also accepts
  that the entry has already ended.
- `src/launchers.rs` — Lutris (`pga.db`) and Heroic (JSON config) readers,
  auto-discovering installed games so `exe_paths`/`game_dirs` don't need
  hand-maintaining for anything either launcher already tracks. See
  "Launcher discovery" below.
- `src/fetch/` — `fetch.py` port. Steam/GOG/Epic (owned games +
  playtime + install scanning), genres and release dates, GOG achievements, art caching
  (Steam + Epic), profile identity. See "Fetch (Steam/GOG/Epic)" below.
- `src/hltb.rs` — HowLongToBeat time-estimate lookup, ported despite
  it scraping an actively anti-scraper site rather than calling a
  stable API. See "HLTB" below.
- `examples/fetch_smoke_test.rs` — manual, not part of `cargo test`
  (it makes real network calls, and refreshes/rotates the real stored
  Epic auth token): scans the real local Steam install, calls the live
  Steam Web API, scans the real Epic install manifest, and refreshes +
  fetches the live Epic library.
- `examples/sync_library_smoke_test.rs` — manual: runs `sync::run` (the code behind `sync_library` and
  `sync_store`, see "Background sync") for Steam against a scratch repo root and data dir (never the
  real ones), using the real APIs at small bounded limits.
- `examples/hltb_smoke_test.rs` — manual: a single direct
  `hltb::search()` call against the real, live howlongtobeat.com, no
  scratch database involved -- just proving the three-request
  discovery/auth/search dance still works against the real site.
- `examples/watch_smoke_test.rs` — end-to-end check for the watcher: spins
  it up against a scratch data dir (never the real one), spawns a fake
  "game" process, and confirms a session gets opened, tracked, and
  closed with the right duration. Takes ~95s to run (deliberately keeps
  the fake process alive past the 60s `MIN_SESSION_SECONDS` floor).
- `examples/smoke_test.rs` — removed in Phase 11a (it only called the removed `views::build_*`);
  the typed-view smoke bins (`tonight`, `library`, `year`, `rewind_view`, ...) replace it.
- `examples/v20_migration_smoke_test.rs` — runs the v20 migration on a
  scratch copy of the real database and asserts the export, the dropped
  tables, an unchanged Up next and a no-op second open.

## Frontend (`../app/`, `tauri.dev.conf.json`)

The frontend is the React + TypeScript + Vite app in `../app/`. Since the
Phase 11 cutover `tauri.conf.json` has `frontendDist = ../app/dist`, the
window `url = index.html`, and `beforeBuildCommand` runs `npm run build` in
`app/` (so `cargo tauri build` builds it; run `npm ci` once first). Plain
`cargo check`/`cargo build` need `app/dist` to exist, because `generate_context!`
embeds it: Tauri stops with "The `frontendDist` configuration is set to
`../app/dist` but this path doesn't exist". CI and the Nix package build the
frontend first. `cargo tauri dev --config tauri.dev.conf.json` loads Vite on
`127.0.0.1:1420`, started automatically.

The window uses the OS's own title bar (`decorations: true`): the React app draws
no title bar or drag region, and capabilities grant no window permissions, so a
frameless window could be neither moved nor closed.

The dev URL deliberately lives in `tauri.dev.conf.json`, not
`tauri.conf.json`. Tauri treats any build without the `custom-protocol`
feature as a dev build, and in a dev build a `devUrl` replaces the embedded
assets (`tauri-codegen`'s `context.rs`). The Nix package is a plain
`cargo build` with no `custom-protocol`, so a `devUrl` in the main config
would ship an installed app that tries to load `localhost`.

Screens reach the backend only through `app/src/api/MothApi.ts`; the Tauri
adapter (`app/src/api/tauri.ts`) is the only file allowed to import
`@tauri-apps/*` (enforced by ESLint), so other platforms add an adapter
instead of touching screens.

Command payloads get TypeScript types from `ts-rs`: a struct with
`#[cfg_attr(test, derive(ts_rs::TS), ts(export))]` is written to
`app/src/bindings/` whenever `cargo test` runs (`TS_RS_EXPORT_DIR` in the
repo-root `.cargo/config.toml`). `ts-rs` is a dev-dependency, so release
builds don't carry it. Commit the regenerated files; CI fails if they
drift. `views::LiveStatus` (behind `get_watch_status`) is the first typed
payload; the rest still return `serde_json::Value` until the phase that
rebuilds their screen gives them a struct.

## Smoke tests (`examples/*_smoke_test.rs`, `examples/common/`)

Manual examples (`cargo run --example <name>`), not part of `cargo test`. Every
one that reads real data goes through `common::Scratch::from_real_data`,
which copies the top-level files of `files/data/` into a fresh temp dir and
deletes it on drop. It skips `art/` and `events/` (big, and nothing a view
needs; the `events/` JSONL folder no longer exists, see "JSONL event log removed"), DB backups (`*.bak*`, `*.backup*`) and store credentials
(`*_auth.json`). `Scratch::open_checked(table)` then runs `db::open` on the
copy and prints that table's row count before and after, so a migration that
loses rows is visible in the output.

They moved from `src/bin/` to `examples/` (A61), so `cargo tauri build` no longer ships them as binaries. CI runs
`watch_smoke_test` (it fakes its own game process); the rest need a real data folder and stay manual.

**Why never the real DB:** `db::open` applies schema changes in place. Until
2026-10-14, `smoke_test.rs` (since removed), `predict_smoke_test.rs` and
`budget_smoke_test.rs` opened `files/data/moth.sqlite3` directly. That was
harmless while every migration was additive, but `MOTH_V20_SPEC.md` Phase 2
drops tables, so running one of them would have migrated the live database
as a side effect.

The watcher, Heroic and sync-library smoke tests build an empty scratch data
dir of their own instead, since they need no real data.

## Database writes in loops

repowise flags every `tx.execute` inside a loop in `repo.rs` (`save_prefs`,
`replace_owned_games`, `record_snapshot`, `sync_discovered_games`, ...) and in
`bin/migrate.rs` as N+1 I/O. They're left as they are on purpose: each loop
runs inside one transaction, so SQLite syncs to disk once per call, not once
per row, and the row counts are a game library's size (hundreds). Batching
would add code without a measurable gain. Revisit if a profile ever shows
one of these on a hot path.

## Schema (`migrations/schema.sql`)

Mirrors games/ownership, sessions, prefs, the event log, purchases, and
derivation-rule history — the entities MOTH_SPEC.md's Phase 1 names
explicitly. fetch.py's enrichment caches (`achievements.json`,
`genres.json`, `prices.json`, `epic_images.json`) and watch.py's
transient/runtime files (`pending_matches.json`, `watch_status.json`,
`rates.json`) are deliberately out of scope: they're re-derived by the
Phase 4/5 ports, not carried forward as history that could be lost.

Notable decisions, since they aren't obvious from the DDL alone:

- **`sessions.start` has a plain index, not a unique one (schema 6, P9/A08).**
  A session's identity is its `event_id`; the old unique start made local writes
  nudge a taken start by whole seconds and made an imported session with a taken
  start fail. Two same-start sessions from different devices now both exist and
  `session_twins.rs` lists them under "Needs your decision": Merge removes the
  one with the later event id through a Reverted event, Keep both dismisses the
  pair (`twins:<low>|<high>` in the synced `inbox_dismissed` list). Both are
  synced facts. `get_session_twins` answers a `DecisionsView` (v22 Phase B, `moth_core::decision_view`): one row per start
  instant (`twins::groups`), so three devices at one moment are one row with "Merge all into one" / "Keep all";
  `resolve_session_twins(members, choice, remove)` takes a row's event ids and merge | keep_both | remove, refuses
  a stale row, Merge of two different games, and Remove unless the row is exactly two sessions of different games.
  A choice is stored as a dismissal on every pair inside the row. Remove one deletes that session on every device
  with the existing `Reverted` tombstone (no new event kind: the newest of Reverted and Restored by (hlc, id) wins,
  so removals converge and a later Restored brings it back); each row says which session a merge keeps
  (`keeps`) and hides Merge for two different games (`can_merge`); `merge_identical_twins` (writer) merges every pair Moth suggests merging in one writer
  transaction, batching the dismissals through `set_events::put_many` (one log fold, not one per pair;
  3000 pairs took 31 s before and 1.6 s after). Nothing merges on its own. A game merge (`merge::union_game`)
  leaves out sessions whose pair was answered Keep both (`merge::kept_apart`). Pairs recorded before P9
  by copying a data folder may be split copies of one session and double count until merged.
  The Nintendo connector still picks a free start per game for
  the same game on two consoles (`free_span`), because it finds its day again by
  game and start. Live saves check an exact repeat (game, start, end) instead of
  a start. Backup files carry no event ids, so a restore still dedupes by
  start and game; old `session_checks` answers keyed `origin:N` no longer match.
- **Pre-log history is a stream (schema 7, P9/A05).** Rows that predate the log
  are adopted as events of `origin-<device>` (name kept in
  `install.prelog_stream`, so a copy of the data folder keeps it), not the bare
  `origin` that was never published. Schema step 7 moves an older database's
  `origin` events, the edits aimed at them and the stored event ids into the
  stream (backup `pre-schema-7` first, `verify` after, a mismatch degrades to
  needs-repair). Folder and Drive export the stream once under its own export
  position (`sync_out_prelog`, `sync_out_drive_prelog`); LAN relays it like any
  device; an install never imports its own stream (`device_sync::is_ours`). The
  developer log gets `pre-log history sent/taken stream=... events=N` lines.
  Known limit: two installs that adopt different raw-SQL rows under the same
  row id in one stream could clash (rare, nothing is lost silently).
- **`owned_games.installed`** is nullable and only ever populated for
  Epic entries — fetch.py's Epic library call reports it, Steam/GOG
  don't. Nullable so "not applicable" stays distinct from "not
  installed".
- **`library_snapshot_games`** is a side table, not a column on
  `library_snapshots`, because only some snapshots carry a per-game
  minutes breakdown (real data: the demo account's older snapshots only
  ever had `total_minutes`; the live account's newer ones also embed
  `games: {appid: minutes}`). No row for a given snapshot just means no
  breakdown was captured, not zero minutes.
- **`prefs.uuid` is not a foreign key to `profiles`.**
  Real `prefs.json` has an orphaned legacy entry — a steam-id-keyed row
  left behind by `migrate_legacy_prefs` because its target uuid already
  existed — with no corresponding profile. That's existing, live
  behavior this schema preserves rather than papering over with a
  constraint the source data doesn't actually satisfy.
- **`prefs.tracking_since`** was originally left out of Phase 1's schema
  as apparent dead cruft — `load_prefs` doesn't `setdefault` it, so it
  looked like a stray leftover field. It isn't: `app.py`'s `build_stats`
  self-inits and persists it the same way `load_profile` self-inits
  `uuid`, just at a different call site. Added during Phase 3 once that
  read path surfaced the gap.

## The Python-to-SQLite migration (history)

`src/bin/migrate.rs` and `src/bin/verify_migration.rs` moved the Python
app's `files/data/*.json` into SQLite once, in August 2026, and diffed the
result back against the JSON. Every install has long since been migrated,
and v20 dropped several of the tables they wrote, so both tools were
deleted in `MOTH_V20_SPEC.md` Phase 2. They're in git history (before
that phase) if an old JSON data directory ever turns up.

## v20 migration (`src/schema_v20.rs`)

`db::open` calls `schema_v20::migrate` on every open. It is idempotent and
does, in order:

1. **Creates the v20 tables** if missing: `prefs_queue` (Up next with an
   explicit `position`), `prefs_dropped`, `shelves` + `shelf_games`,
   `plan_pins`, `plan_due`, `saved_views`, `game_identity` (store appid to canonical game,
   for copies), `prefs_ownership`, `recon_ignored`, `inbox_dismissed`,
   `settings_values`, and the local account placeholders `account` and
   `devices`.
2. **Adds `sessions.device` and `sessions.kind`.** Existing rows are
   backfilled from `source`: `NULL` (the watcher) becomes `auto`,
   `recovered` (an accepted store-hours gap) becomes `untracked`, anything
   else (manual, imported) becomes `manual`. New rows set `kind`
   explicitly through `repo::append_session`.
3. **Exports, then drops, the removed features.** If any of
   `REMOVED_TABLES` (moods, check-ins, ratings, notes, prices, purchases,
   goals, pinned views, dismissed suggestions) or `REMOVED_PREFS_COLUMNS`
   (currency, spending caps) still exist, every row is written to
   `removed-features-export-2026.json` beside the database first, fsynced,
   and only then dropped in one transaction. The export never overwrites:
   a second file becomes `…-2.json`. With no directory to write to (an
   in-memory database), the migration refuses to drop anything.
4. **Moves Up next** from the unordered `prefs_selected` into `prefs_queue`,
   keeping SQLite's insertion order as the position, for every user ID
   (real installs carry a leftover legacy ID; it keeps its own queue).
5. **Turns tags into shelves**: each distinct tag becomes a shelf of that
   name with the same games, then `prefs_tags` is dropped. `Prefs.tags` is
   still the in-memory shape (appid to shelf names), so the old UI keeps
   working; saving rewrites memberships but never deletes a shelf, because
   in v20 an empty shelf stays until the user deletes it.
6. **Renames the Settings keys** (`track_auto` to `detect_games`) and drops
   switches v20 doesn't have. See "Settings".
7. **Account table.** `account` is `(uuid, handle)`: the local handle. Older
   databases also had `name`, `email`, `signed_in`, `plan`, `sync_on` and
   `last_sync` from the retired accounts feature (A45 C1). When any of them
   exists, `migrate` first writes `moth.sqlite3.pre-account-drop-<stamp>` with
   the same `VACUUM INTO` helper (never overwrites; a failed backup aborts), then
   runs `ALTER TABLE account DROP COLUMN` for each inside the shared
   immediate transaction (the bundled SQLite supports it). A second open
   finds no legacy column and does nothing; in-memory and fresh databases
   get no backup. `uuid` and `handle` are untouched, so `load_handle` and
   `repo::current_user` keep working.

`prefs_worth_noting` is deliberately kept until Phase 6 rebuilds Tonight:
the old Sessions tab still reads it. `inbox_dismissed` is its v20
replacement.


### Data-safety hardening (2026-10-14 audit)

- **Backup first.** When a database still has old tables (a removed-feature
  table or column, `prefs_selected`, `prefs_tags`, or sessions without
  `kind` that hold rows), `migrate` runs `VACUUM INTO
  moth.sqlite3.pre-v20-<YYYYMMDD-HHMMSS>` (`-2`, `-3` on a clash; it never
  overwrites) before touching anything, so WAL contents are in the copy. A
  failed backup aborts the migration with the database untouched. Already
  migrated, fresh and in-memory databases get none. After that the session
  columns, the Up next/shelf moves, the toggle renames and the drops share
  one transaction; the JSON export is written before it and is idempotent.
  `v20_real_migration_smoke_test` dry-runs all this on a scratch copy.
- **Same-minute sessions.** `idx_sessions_start` is unique, so
  `repo::append_session` moves a taken start earlier by whole seconds (end
  moves with it, so nothing lands in the future) and returns the start it
  stored; Undo uses that value.
- **Future timestamps.** CSV import ends now (start = now minus the hours)
  and is `untracked`; a store-check Fix ends now and is `untracked`; a
  logged session may not end in the future. `play`, `live_swap` and
  `library_log_session` reject appids that are neither owned nor local games.
- **Finished keeps its date.** Re-finishing (single or bulk) keeps the
  existing `completed_at`. Shelf names are trimmed, 1 to 60 characters.
- **Launch URLs** percent-encode every store/launcher id (`moth-core/src/launch.rs`).
- **CSP.** `withGlobalTauri` is off (the app imports `@tauri-apps/api`) and
  `script-src-attr 'unsafe-inline'` is gone (only the removed old page had inline
  handlers). `script-src` is `'self'`; `style-src-attr 'unsafe-inline'` stays for
  React inline styles (not redundant: Tauri appends nonces/hashes to `style-src` in a
  release build, which makes the browser ignore that directive's `'unsafe-inline'`).
  Images allow `art:` (covers), `data:` and the Steam CDN hosts; the `asset:` protocol
  is not listed because its Cargo feature is off. `connect-src` is Tauri IPC only; `tauri.dev.conf.json` adds a `devCsp`
  with Vite's HMR origin and inline scripts for React Refresh.

## Settings (`repo::SETTINGS_TOGGLES`, `repo::SETTINGS_VALUES`)

On/off switches live in `settings_toggles`; multi-choice settings
(`idle_minutes` 15/30/45/60, `screen` auto/desktop/tv, `text_scale`
1/1.12/1.25) live in `settings_values` and are validated against their
allowed values on write and on read (an unknown stored value falls back to
the default). Defaults are the v20 prototype's `SDEF`: detection, manual
sessions, achievements, the store-hours check, release alerts, free-night
reminders, store-mismatch alerts, the public Rewind link, lit by play and
covers default on; goals and streaks, anonymous usage,
high contrast and reduce motion default off. Week start and weekly hours
stay on `prefs`, since the maths reads them.

The watcher reads `detect_games` each poll and gates the wishlist
release-day notification on `notify_release_alerts`. v2's personal-record
notifications and the 3-minute "ignore short sittings" floor were removed
with their switches; a session needs one minute to be saved, as in v20.

## Undo (`src/undo.rs`)

Every mutating command a v20 toast offers Undo for returns an `undo`
token in its response; `undo(token)` reverts it once. Tokens live in
memory (the last 50), so undo is for "not that", not history.

- **Prefs changes** (statuses, Up next, shelves, plan pins and due dates,
  hour fixes, wishlist, hide) store the prefs before and after. Undo
  restores only the fields that change touched, and only where the
  current value still equals what the change wrote, so undoing an older
  change never clobbers a newer one.
- **Session edits** store the affected games' sessions before the edit
  and the row ids that existed right after it. Undo deletes exactly those
  rows by id and reinserts the originals, so a session the watcher records in
  between is left alone.
- **Imports** store the sessions and local games they created.

`remove_game` and `track_game` return no token: they also change watcher
config and owned-game rows that a prefs restore can't put back, and a
token that only half-undid them would mislead.

- **Recent changes keep their tokens** (2026-12-09). Notifications › Recent changes lists the last five
  changes that came with Undo (`app/src/shell/recentChangesState.ts`) and sends their tokens through
  `keep_undo_tokens` whenever the list changes. `UndoStore::push` and `put_back` drop the oldest token the
  list does not show when the store is full, so a shown change stays undoable however many other changes
  happen meanwhile (at most 20 tokens are kept this way). Undoing an older change after newer ones is safe
  for the same reasons as above: prefs and session undos only restore what still equals what the change
  wrote, and answer "Nothing to undo — it changed again." otherwise.

## Pacing/stats port (`moth-core/src/planner.rs`, `moth-core/src/stats.rs`)

`planner.py`/`stats.py` are the actual product (DESIGN.md §7's pure-module
rule) — the port is a translation of already-validated logic, not a
redesign. A handful of decisions weren't obvious from a literal line-by-
line translation and are recorded here rather than as inline comments:

- **No `date.today()` fallback.** The Python originals default several
  optional `start`/`today` parameters to `date.today()` when the caller
  omits them — an internal date read the pure-module rule (`DESIGN.md`
  §7, `AGENTS.md`) explicitly forbids for the Rust port. Every date/`start`
  parameter here is required, not optional; callers must pass "now"
  explicitly. This is a deliberate deviation from the Python source, not
  an oversight — flagged per MOTH_SPEC.md's "surface it, don't guess"
  instruction for cases where porting isn't 1:1.
- **Rounding parity (`numeric::round`).** Python's `round()` is
  correctly-rounded against the float's true decimal value with ties to
  even (e.g. `round(0.125, 2) == 0.12`, not `0.13`) — not the round-half-
  away-from-zero most languages default to. `numeric::round` reuses
  Rust's own correctly-rounded float formatting (`format!("{:.N}", x)`,
  which is also tie-to-even) and reparses it, rather than hand-rolling
  scale/round/unscale arithmetic that would silently diverge from Python
  on exact ties. Every `round(x, n)` call in the two modules goes through
  this, not `f64::round`.
- **Date-plus-weeks truncation (`date_plus_weeks` in `planner.rs`).**
  Python's `date + timedelta(weeks=w)` for fractional `w` normalizes the
  timedelta into whole days plus leftover seconds, then `date.__add__`
  uses *only* the whole-days component — silently truncating toward zero,
  not rounding. `pace_verdict` and `build_plan`/`budget_plan`'s finish-date
  math depend on this exact truncation for test parity, so
  `date_plus_weeks` replicates it via `(weeks * 7.0).floor()` rather than
  rounding to the nearest day.
- **`GapOffer`/session lookups compare `NaiveDate` `Display` output
  directly** (e.g. `snapshot.at.to_string()`) instead of re-parsing —
  `chrono::NaiveDate`'s `Display` is exactly ISO `YYYY-MM-DD`, so this is
  a safe, direct substitute for the original dict keys, which were the
  raw JSON date strings.

## Command layer (`src/commands/`, `src/views.rs`)

MOTH_SPEC.md Phase 3's `fetch()` vs `invoke()` question was resolved in
favor of `invoke()` (the recommendation in MOTH_SPEC.md, taken as
confirmed). The React app imports `invoke` and `listen` from `@tauri-apps/api` and `withGlobalTauri`
is off (see CSP).

Scope was narrowed from app.py's full 38-route surface to the ~32 routes
the four current pages actually call (checked by grepping every
`fetch(` call site first). Not ported as commands, because nothing in
the UI calls them yet — same as their status in the Python app:
`/api/milestones` (GET; `build_milestones` still runs internally, just
not exposed — `build_profile` uses it for "since you last looked"),
`/api/milestones_seen`, `/api/purchases` (GET), `/api/pinned`,
`/api/tags`, `/api/session` (the standalone add-a-session POST, distinct
from `/api/game/session`), `/api/events_summary` (app.py's own docstring
says this one "not wired into any page yet").

Command argument names are Rust `snake_case`; Tauri v2 converts to/from
JS `camelCase` automatically at the `invoke()` boundary (e.g.
`untracked_minutes` ↔ `untrackedMinutes`). Struct-typed command
parameters (`PrefsPatch`, `SessionEdit`, `GoalAction`, `ImportRow`) are
deserialized by serde directly, which does *not* get that conversion —
their JSON keys must match the Rust field names exactly. Since those
names were chosen to match app.py's existing POST body shapes
(`new_start`, `period_start`, `hours_played`, ...), the pages' JSON
body-construction code needed no change beyond wrapping it in the
outer named parameter.

One thing a literal HTTP-to-IPC port doesn't have an equivalent for
yet, left as an explicit gap rather than solved under Phase 3:

- **Clean-URL navigation.** app.py's `PAGE_ROUTES`/`page_route()`
  rewrote `/`, `/library`, `/plan`, `/game/<id>` to the right HTML file.
  Tauri's asset protocol serves actual filenames, so nav links and
  `<a href>`s were rewritten to `profile.html`/`library.html`/
  `plan.html`/`game.html?appid=<id>` (query param, since there's no
  route table to parse a path segment). This whole navigation model is
  known-temporary: MOTH_SPEC.md Phase 6 replaces separate-page
  navigation with a single tab-shell, which will delete it outright —
  so the fix here is the minimal mechanical one, not a routing layer.

`auto_discovered` installs in `/api/watch_list`'s response are always
`[]` — that field depends on `fetch.py`'s `steam_installed_games`/
`epic_installed_dirs`, which isn't ported (Phase 5). `hand_registered`
and `pending` (both DB/JSON-backed already) are real.

## Cover art (`lib.rs`'s `serve_art`)

`files/data/art` sits outside `frontendDist` (`files/web`), so a plain
`<img src="/art/...">` never had anywhere to resolve to. A `files/web/art`
symlink into `files/data/art` looked like a fix and even listed the right
files, but Tauri's static-file resolver canonicalizes each request path and
rejects anything that escapes `frontendDist`'s root — symlink or not — so
every request 404'd anyway and every page silently fell back to its
placeholder art.

Real fix: a custom `art://localhost/<file>` protocol (`register_uri_scheme_protocol`
in `lib.rs`), reading straight from `data_dir/art/` — the same role app.py's
dedicated `/art/` route played. All five `<img src>`/`background-image`
call sites across `profile.html`/`game.html` point at `art://localhost/...`
now instead of `/art/...`. Filenames are restricted to `[a-zA-Z0-9_-].jpg`
before hitting the filesystem, since the requested path comes straight off
the URI.

## Cover cache and sharing (`covers.rs`, `share.rs`; Phase 9)

**Layout.** Everything stays flat in `data_dir/art/`, so `serve_art` is unchanged (it only
ever resolves a bare file name). Per Steam game: `{appid}_cover.jpg|png` is the background-filled
cache, `{appid}_cover.miss` (empty; its mtime is the attempt time) records a 404 or unusable image,
and `.part` is a temp file renamed into place. `serve_art` has no content type for `.miss`/`.part`,
so those answer 404. A non-empty `{appid}_portrait.*` always wins and is never touched: that name is
what `set_game_art`/`upload_art` write and what the legacy sync step (`fetch::fetch_art`) saves
(a 0-byte portrait there means "Steam said 404" and counts as no cover). When a portrait exists the
now-shadowed `_cover` copy is deleted.

**Smaller copies (`art_thumbs.rs`, performance pass six).** `art://localhost/{file}?w=240|480` answers a
copy that still covers a 2:3 box that wide (any other `w` snaps up to the next step; above 480, WebP,
wide art and pictures already that small get the original). It is made on first request on the
blocking worker and kept in `art/thumbs/{file}-{length}-{modified ms}-w{width}.jpg` (`.png` when the
picture has transparency), so a changed cover gets a new name and never serves an old copy. The
copies go with their cover in `remove_kind`/`store_kind`, the older copies of a cover when a new one
is made, and every stale one in each cover fill (`clear_stale_thumbs`); delete-all takes the whole
`art` folder. `ArtIndex::scan`, cover sync and the LAN cover exchange only read files directly in
`art/`, so the copies are never synced. Library tiles ask for 480, list rows and Tonight's small
thumbs for 240; the card keeps the full picture.

**Which games and when (Phase 9 as first built; the current planner is under "Planner" below).** `moth_core::covers::plan` (pure; ages in whole days are measured
by `covers.rs`) picks missing covers first, most played first, then covers older than 90 days,
oldest first, with no cap per run, skipping user-set covers and misses younger than
30 days. `covers::spawn_fill` runs it on its own thread (triggers: see "Planner" below), two workers with a 250 ms pause, giving up after three network errors in a row (an offline start
makes a few quick failed requests and writes no marker). Order tried: `library_600x900.jpg`, then
`header.jpg`; a body must be under 4 MB and start with JPEG, PNG or WebP magic bytes, so a captive-portal
page is never stored. While a fill runs the webview gets `covers-progress` at most every 1.5 s after a cover is
stored (`PROGRESS_EVERY`). Only first run's Lighting listens to it (it re-reads the cover map and its own view, so the
wall and import bar fill as covers land); nothing else refetches mid-fill. `covers-changed`, which refreshes the cover
map for every screen and bumps the shell's revision, comes once at the end of any fill that planned work.
`covers::filling()` is true from `spawn_fill` until the last fill ends (an `ActiveFill` guard drops it unless another
fill was asked for meanwhile), and it ends before that last `covers-changed`, so first run reads the finished state
when it reloads. A request whose launch is refused (background paused, shutting down or wiping) while no fill runs
ends the active state at once (`request_fill`), so the import bar and title never stay on "Storing covers" (2026-12-04, review round 4: every request is counted in `REQUESTS` under `ACTIVE_LOCK`, and a refused launch, a refused respawn or an ending fill clears the state only if no request came in since it looked, checked and cleared under the same lock; `ActiveFill::start` sets the state again when a fill really starts, so a refused launch racing a request whose job is still on its way can no longer leave a real fill reading as done); the
request itself is kept for the next fill.

**Where URLs come from.** `get_cover_urls` returns one map (own cover, else cached cover as
`art://localhost/{file}?v={mtime in ms}`, else the Steam CDN address for a Steam id; Windows/Android use
`http://art.localhost/`). One command rather than a field on every view row: `CoverRef` and the
Tonight/Library/Year rows are generated types used by dozens of components, and the Rewind work adds
more; the map changes none of them. `coverImage.ts` just looks the appid up. CSP needs no change:
`img-src` already lists `art:` plus both `art.localhost` forms. `serve_art` answers with
`Access-Control-Allow-Origin` for the app's own origins only (`art_cors::allowed_origin`; `tauri://localhost`,
`http://tauri.localhost`, `http://127.0.0.1:1420` in dev) so the share canvas can draw `art://` covers with
`crossOrigin="anonymous"` without tainting; any other origin gets no header.

**Sharing.** `save_share_image` takes the PNG as base64 (a `data:` prefix is tolerated), checks the
8-byte PNG signature and a 20 MB cap, opens the native Save dialog from Rust
(`tauri-plugin-dialog`, `blocking_save_file` on the async command thread) and writes the file the
person picked; the page never names a path and there is no `fs` permission. The suggested name is
reduced to `[A-Za-z0-9_-]` plus `.png`. `copy_share_image` runs the same checks, decodes with the
`png` crate to RGBA and calls `tauri-plugin-clipboard-manager` (2.4.2) `write_image`. The command
runs on the Rust side, so no clipboard permission is granted to the webview: Rust writes the image.
Smoke test: `cargo run --example covers_smoke_test` (5 real covers into a scratch dir).

## Art for every game (`covers.rs`, `art_net.rs`, `art_fetch.rs`, `cover_files.rs`, `change_cover.rs`, `sgdb_key.rs`; Phase 12b-1)

**Resolution order** (`moth_core::covers::resolve`, highest first): `Custom` (a picture the person chose,
`{key}_custom.*`) > `Portrait` (art the account sync saved, `{key}_portrait.*`: Epic's, or an old upload) >
`Cover` (the store's own tall cover, `{key}_cover.*`: Steam, GOG) > `SteamGridDb` (`{key}_sgdb.*`, only with the person's key) > `Lutris` (`{key}_lutris.*`) > `Wide` (one
banner slot, `{key}_wide.*`, cropped by the tile; filled by GOG's background, a Lutris.net banner, Steam's `header.jpg` or the hashed header) >
`Connector` (`{key}_store.*`, the picture a store connector's own answer named; see below) > `Icon` (a phone app's icon) > the
generated placeholder. `key` is `sanitize_art_key(appid)` (`:` becomes `_`, only `[A-Za-z0-9_-]`, 80 chars) and
is the only thing a file name is built from. `get_cover_urls` scans the folder once (`cover_files::ArtIndex`)
and answers the best file per game; a Wide file gets `&fit=wide` on its `art://` URL. A custom cover is a new
name rather than `_portrait` because `_portrait` is also what the sync step writes: reusing it would make
"Remove custom cover" delete Epic's art. Old `_portrait` uploads still win over store art as before. Store art
under a custom cover is kept, so removing the custom cover shows it again.

**Sources.** Steam: unchanged. GOG (keyless, `stores::CoverSource::Gog`): first GamesDB
`gamesdb.gog.com/platforms/gog/external_releases/{id}` -> `game.vertical_cover.url_format` (a template with
`{formatter}` and `{ext}`; tried as `glx_vertical_cover.jpg`, then `.webp`, then the untouched original; a candidate that downloads wide is skipped by the guard in `gog_gamesdb_cover`), then
the product API `api.gog.com/products/{id}` -> `images.background` as a Wide banner. Lutris.net, for games no store covers
(local/STOVE/miHoYo, itch.io, Xbox, Epic games the sync left without art, GOG/Steam games the store has no art for):
`lutris.net/api/games?search={name}` -> `results[]` with `name`, `slug`, `year`, `coverart`, `banner_url`; the
cover is taken, else the banner. **These response shapes are written from the services' public behaviour and
have not been checked against the live services** (no network where this was built); a changed list envelope or a
non-JSON reply means "try again later" (no marker), changed item fields mean "no art found", and the sizes/formatter names are the first thing to
check against a real response. `{key}_cover.miss` / `{key}_lutris.miss` (empty, mtime = attempt time) keep
failures for 30 days; GOG/Lutris results that are only a banner also leave the miss marker (a tall cover is
still wanted). Lutris is asked about a game only when nothing better is on its way (`covers::wants_lutris`): no
chosen/synced picture, no store cover, and the store has no keyless source or already failed within 30 days. A
found Lutris cover is kept; there is no refresh.

**The store connector's own picture (2026-11-14).** Some connectors already receive a picture address in an
answer they fetch for the library: PlayStation's play history (`titles[].imageUrl`, host
`image.api.playstation.com`), Xbox's title history, from OpenXBL and from the Microsoft-account connector
alike (`displayImage`, hosts `store-images.s-microsoft.com`, the one host whose `http://` addresses are moved to
https, and `images-eds-ssl.xboxlive.com`), itch.io's owned keys (`game.cover_url`, `img.itch.zone`) and
Nintendo's daily summaries (`playedApps[].imageUri`, the largest size, on its `baas.nintendo.com` image CDN).
`moth_core::connector_art` reads them (every address must pass `art_hosts`, whose `CONNECTOR_HOSTS` list holds
exactly those five hosts), the connector keeps them in `connector_art.json` (`connector_art::remember`: an
address is added or replaced, never removed by a read without it; Delete all removes the file), and the fill's
last phase downloads one for a game that still has no picture at all, after the store, SteamGridDB and Lutris
phases (`covers::wants_connector`), through the same `art_net` fetcher (allow-list, magic bytes, size cap). It
sends no name, so the `art_lookup` switch does not hold it; a miss waits 30 days (`{key}_store.miss`), a found
one is kept. No request is made to find a picture. Epic's art was already kept (`Portrait`, from the account
sync). EA's GraphQL query asks for names only, so it has no picture to keep. The live answers' image fields are
as the services are publicly known to send them; they were not tried against the services here.

**SteamGridDB** (optional; the person's own key, saved in the keychain as `sgdb_api_key` and listed in
`secrets::KEPT_IN_KEYCHAIN` and Delete-all's `is_moth_entry`). Without a key nothing is sent to it. With one, a game
no store covers is searched by name (`www.steamgriddb.com/api/v2/search/autocomplete/{name}`), the one clearly
matching game's tall, still, not-adult, not-humour grids are listed (`/api/v2/grids/game/{id}?dimensions=600x900...`),
and the best three by score are downloaded from `cdn2`/`cdn` until one is a tall image. Stored as `{key}_sgdb.*`; a
miss leaves `{key}_sgdb.miss` (30 days). Saving a key clears every `*_sgdb.miss`, since earlier markers may come from
a missing or wrong key. The key is checked with one search call when it is saved (a 401 refuses it; a network
failure or a 403 does not). `key_rejected` is set only by a 401 whose final address (after any redirect) still passes
`sgdb_may_send_key`. In `art_fetch`, only a 404 or 410, a per-request refusal (`Reply::Declined`: 400, 414, 422 only) on the name search (on the grids call, which names a game id already found, the same refusal is transient: one rejected request shape must not mark every game for 30 days) or a 200 `{"success": true, "data": []}` is "nothing there" (`Net::Nothing` or an empty list; the 30-day marker).
Everything else is "try again later" (`Net::Transient`, no marker, the phase stops after three transient replies in a row; a game whose name search answered with no clear match, `Outcome::Unmatched`, neither counts nor resets the run; every other outcome counts or resets as before, and a failed name search counts as a transient): any other 4xx (401, 402, 403, 405, 408, 429, 451 ...), 5xx,
network errors, an oversize or wrong-type reply, a redirect to an unlisted host, and any 200 that is not a `success: true` envelope with a
`data` array (non-UTF-8, junk JSON, `success` missing or false). `moth_core::art_sources::parse_sgdb_games` / `parse_sgdb_grids`
return `None` for such a body and `Some(vec![])` for a valid empty list, so the envelope is parsed once. A 401 later in a run
stops the SteamGridDB phase for that run and writes no marker (`Outcome::Rejected`), so a revoked key never blocks every game for 30 days.
The keyless sources (Lutris.net, Steam's browse call, GOG's APIs) treat an unusable reply (401, 402, 403, 405, 451, a wrong content type, an oversize body, an off-list redirect) and, for Lutris, a 200 that is not a list as transient too, so a service-wide block is not saved as a 30-day miss. 404 and 410 from the two fixed API routes (Steam's `IStoreBrowseService/GetItems/v1` and Lutris.net's `/api/games`) are transient too (Nenad, 2026-10-28): a retired route would otherwise read as "no art" for every game, write 30-day markers and reset the give-up counter; `art_fetch::get_parsed_with` takes the answer to a 404/410 (`gone`) from each caller. Per-product routes (GOG, SteamGridDB) keep 404 and 410 as "nothing there", as do 400, 414 and 422. A 200 from Steam's browse call or a GOG API that is not a JSON object or array, and any JSON reply that is not UTF-8, is transient too; a JSON object without the expected fields stays "nothing there" (Lutris excepted, above). **Open decision (the whole store phase, Steam browse and GOG calls):** a Steam browse call, or a GOG GamesDB or product call, that keeps refusing (403/405/451, an off-list redirect, a wrong content type) never gets a store miss marker, so that game stays on the placeholder, is retried on every fill, is never handed to SteamGridDB or Lutris, and three such games at the head of the store queue end the store phase at the same point every run, starving the games behind them. Either a wait marker or treating a per-product refusal as "nothing there" for these calls would fix it. The same starvation applies to the SteamGridDB phase: games that fail transiently on every run (no marker) are the first unsettled games every fill, so after three of them the phase stops before reaching lower-ranked games; the options are the same (a short wait marker that sorts retried games last). Open, awaiting Nenad's decision. Image downloads (`get_image`) still treat a refusal (`Unusable`) as "nothing there" and write a 30-day marker; a CDN-only block while the API answers would mark every game the phase reaches. Open decision with the same trade-off (some CDNs answer 403 for a missing object).

**Open, unverified:** a Steam browse 200 that is valid JSON but lacks `response.store_items` (e.g. `{"response":{}}`) is currently "nothing there" and writes a 30-day marker; if Steam reports backend failures that way it would mark hashed-art games. It needs a live check of an unknown appid before it is made transient.

**Which limit applies to which store's sync art.** Steam art is capped by `art_limit_per_run`, falling back to
`lookup_limit_per_run` (one request pair per game to Steam's CDN). Epic art ignores `lookup_limit_per_run`: it
costs one catalog request per 40 items plus one CDN download per image, so only an explicit `art_limit_per_run`
limits it (`Config.epic_art`). Without one, a sync handles every pending Epic item, checks the Cancel gate
between lookups and downloads, reports `SyncPhase::Art` progress under store `epic`, and a failed download
leaves that one item for the next sync without stopping the rest. A zero-byte `epic_{id}_portrait.jpg` is
written only when the catalog answered for the item and listed no usable image; it settles the sync step but is
not art (`ArtIndex` ignores empty files), so the game shows the placeholder and stays eligible for Lutris.
A failed or missing catalog answer writes nothing and is retried next sync.

**Planner.** `moth_core::covers::plan` (pure) returns `Plan { store, sgdb, lutris }` from `CoverState`s measured by
`covers.rs`: missing first (most played first), then store covers past 90 days; no cap on store or Lutris
jobs per run (Lutris was 15; the old caps of 40 left a fresh 216-game GOG library needing five syncs, so a sync now runs until done; a failing network still stops a phase after three errors in a row). `fill` runs store jobs on two workers (250 ms pacing), SteamGridDB jobs on one worker (400 ms, `SGDB_PACE`) and Lutris jobs one at a time (400 ms,
plus a pause between a game's own requests); each phase gives up after three network errors in a row, and in the SteamGridDB phase a game whose name search answered with no clear match (`Unmatched`) neither counts nor resets the run, so unmatched games between refusals do not hide a refusing service (offline
makes a few quick failures and writes nothing). Runs one at a time
(`spawn_fill` is the one entry point, used at startup, after a finished, cancelled or failed sync, after `set_sgdb_key`, when the `art_lookup` switch is turned on (or an undo turns it back on), after a restore (finished or failed) once its quiet-period pause is dropped and after a CSV import that added games: what a fill reads (the key, the games) may have changed, so it stores `FILL_AGAIN` and calls `launch`. The store comes before `spawn_job`, so a fill finishing in between cannot lose the request, and a refused job (paused, shutting down or wiping) still leaves it for the next fill; the runner's own respawn only *reads* the flag, and a refused respawn with no fill running clears `ACTIVE` as `request_fill` does, so the import bar does not say covers are still being stored. `FillGuard::take` clears the flag when it wins the slot, because the winner reloads the key and the games itself. The runner takes the slot, fills once, drops it (before the respawn, so the respawn can take it) and, if the flag is set, `launch`es again: at most one extra run per request. A run cut short by a pause, the exit or a wipe cannot respawn: the pause, exit or wipe that cut it short is still in effect and `spawn_job` refuses on that same condition, so the next startup, sync, key save, switch turned on (or undone back on), restore or CSV import that adds games asks again. A source-scan test in `covers.rs` checks that `set_setting_now` and `undo_change_now` spawn the fill after the change, even when building the answer fails. A pause that times out as Stuck can leave a request in flight; tracked as an ask. The delete-all resume paths are unchanged). The fill stops when its `Work` is cancelled (pause, exit or wipe: the ledger includes `Wiping`). The `work()` loop checks before each job, so before the first GOG GamesDB, Lutris or SteamGridDB request, and `art_fetch` checks between a lookup's later requests (each Steam image and the browse call, each GOG image and the product call, the SteamGridDB grids call and each grid download, and so on), not just between games. The SteamGridDB and Lutris phases also stop when the `art_lookup` switch is turned off meanwhile (`lookup_watch` re-reads it from the database at once when a switch was written in this process, which `repo::set_settings_toggle` counts in `TOGGLES_WRITTEN`, and otherwise at most every 30 s for a switch synced from another device; a failed read counts as off; store covers go on). When the switch is off at the start, `fill_key` gives no key and `plan` no name jobs, so the watch is not needed. A picture that finishes as a stop arrives is stored and counted, from any source (`work()` records the outcome before its stop check), so `covers-changed` is emitted; only a `Missing` or `Unmatched` outcome's marker is skipped (a wide result's tall-cover marker is written in `store_result` before the stop check). `store_result` also takes `wide_taken`: a Lutris banner never replaces a wide image already in the slot (it counts as `Missing`). It is read from the index the Lutris phase was planned on (`plan_and_index`, scanned again only when pruning removed files), not from a fresh scan of the art folder per banner.
`FillSummary`'s counts are the only thing logged. Order inside `fill`: store, then SteamGridDB, then Lutris. Lutris is
planned again after SteamGridDB has run (`Limits::sgdb_done`), so it no longer waits on a SteamGridDB phase that
stopped or failed transiently this run, and it is never asked for a game SteamGridDB already covers
(`sgdb_age_days` set). A game whose store job ran this run still waits for the next run.

**Privacy.** Lutris.net lookups send the game's name (nothing else); SteamGridDB lookups send the name and the person's key
to steamgriddb.com. Both are the `art_lookup` Settings switch
(Privacy; default on; `moth_core::cover_view::LOOKUP_*` hold the copy). Off: the planner returns no Lutris or SteamGridDB jobs,
so nothing is sent, and the background fill does not even read the key (nor while background work is paused for a locked keychain). SteamGridDB also needs the key. The card's "Choose from search" is an explicit action by the person and searches regardless of
the switch; its dialog says what is sent. Beyond the name (and, for SteamGridDB, the key) nothing leaves: no appid, path or hours.

**Security.** One allow-list (`moth_core::art_hosts`): https only, default port, no credentials, exact hosts except Epic:
`api.gog.com`, `gamesdb.gog.com`, `images.gog.com`, `images-1..4.gog.com`, `images.gog-statics.com`,
`lutris.net`, `www.lutris.net`, `www.steamgriddb.com` (API), `cdn.steamgriddb.com`, `cdn2.steamgriddb.com`,
`cdn.cloudflare.steamstatic.com`, `shared.akamai.steamstatic.com`, `api.steampowered.com`, `thumbnails.libretro.com`,
and the Epic domains `epicgames.com`, `unrealengine.com`, `epicgamescdn.com`, which match the domain and any subdomain on a dot boundary (`evilepicgames.com` fails).
`HttpFetcher` refuses an unlisted address before sending, follows at most
three redirects and only to listed hosts, sends `User-Agent: Moth/<version>`, has 10 s connect / 15 s total
timeouts, caps bodies (1 MB JSON, 4 MB images, checked on `Content-Length` and while reading), and rejects a
wrong content type; addresses named inside a response pass the same list again before they are requested. Images
must match JPEG/PNG/WebP magic bytes and, when the header gives a size, be 64-8000 px and no more than 5:1
(`moth_core::art_image`). **The SteamGridDB key** is attached as a Bearer header only by a call that asks for it
(`Want::ApiJson`, used by `sgdb_search` and `sgdb_grids`) and only when the address passes `sgdb_may_send_key`
(https, `www.steamgriddb.com`, default port, no credentials), never by matching the address of an arbitrary fetch: an
answer from Lutris or GOG that names an API address as a cover is fetched as an image and gets no key. Moth does not
refuse redirects; it relies on reqwest removing `Authorization` when a redirect changes host or port (tested with two
stub servers), and the redirect policy only allows listed hosts at all. The header is marked sensitive. A failed request carries no URL or error text. Files are written to `.part` and renamed;
leftover `.part` files are removed at the start of a run. The page never supplies a path: Change cover opens the
dialog from Rust (`tauri-plugin-dialog`, filter png/jpg/jpeg/webp), reads at most 8 MB, checks magic bytes and
size, and stores the bytes under the sanitized name without re-encoding (no JPEG/WebP encoder is bundled); the
search dialog's choice is a source (`PickerSource`, an enum Rust validates) and a slot number 0-5 into thumbnails Rust itself downloaded.
Each source has its own slots: `{key}_try{n}.*` for lutris.net and `{key}_sgdbtry{n}.*` for SteamGridDB, and a search of one source
(`CoverSearches`, keyed by game and source) supersedes and clears only that source's thumbnails, so the dialog can keep both tabs'
results and a pick always reads the slot of the tab it was made on. `choose_cover` calls `CoverSearches::cancel`, which supersedes
both sources' searches of that game (an in-flight one on the other tab stops at its next check) and clears their thumbnails; thumbnails are also swept
when older than an hour at the start of a run. Each search command takes its ticket (`begin`) first, right after the wipe and library check and before
the library load or the keychain read, so ticket order is request order. A search that a newer one, a cancel or a wipe overtook answers with an error, never a
short list, so the dialog never keeps it as "no covers". The wipe flag is checked before each request, after the search answer arrives and before the folder is
created (an answer already in flight when a wipe starts cannot create it). `SearchTicket::store` checks, under the searches lock, that the ticket is still current and no wipe is running, then writes the one file;
that guarantees a superseded search writes nothing from then on, not that a wipe starting just after the check cannot race one already-checked write
(the wipe removes the art folder afterwards). Tests point the fetcher
at `stub_http` with the stub's origin as an extra allowed address (the first one plays the API host); the constructors that do this (`for_stub`, `for_stubs`) exist only in test builds, and in production the extra-origin list is empty.

**SteamGridDB picker rule.** The SteamGridDB tab shows covers of the one clearly matching game (`match_sgdb`) alone, with that game
taking all six slots; with no clear match it shows the first three autocomplete results (`PICKER_CANDIDATES`, chosen by
`moth_core::art_sources::sgdb_picker_games`), each option titled with its game and carrying its release year (`release_date` in
unix seconds, read as a year); `sgdb_picker_games` also returns whether there was a clear match, and the dialog text says these are
SteamGridDB's closest results exactly when there was no clear match and at least one picture is shown (two results with the same name are a tie, not a match). `sgdb_options` first fetches the grids lists of
all candidate games (at most three calls), then downloads round-robin across the lists that still have entries, one candidate per game per turn in game order,
until six options or the shared cap of `PICKER_SLOTS + SPARE_RESULTS` downloads, so a game with many covers cannot starve the next and slots a game leaves unused go to
whichever games have covers (a clear match is one list and gets every slot; option slot numbers stay contiguous). The SteamGridDB tab also skips pictures that download wide (`change_cover.rs`). Both pickers skip a download that `art_image::check` would refuse at pick time, such as one with no readable size, so every offered picture can be picked. Two flags are shared by both pickers (`search_options` for lutris.net and `sgdb_options`). The dialog depends on the exact sentence `cover_view::PICTURE_GONE` ("That picture is no longer available. Search again."): `CoverSearchDialog.tsx` matches it to offer Search again, and a source-scan test keeps it and the fixture in step. `unreachable` is set only by a failed grids answer (SteamGridDB: which also stops further grids calls; lists already fetched are still used) or a failed thumbnail download (which does not stop other downloads); a failed search answer returns `SEARCH_UNREACHABLE` / `SGDB_UNREACHABLE` immediately. With nothing found and only the flag set the answer is `SEARCH_UNREACHABLE` / `SGDB_UNREACHABLE`, not "no covers" (a 404 is just empty). `store_failed` is set when a downloaded picture cannot be written or addressed, including a store refused because the ticket was superseded or a wipe began; with nothing found and it set the answer is "Couldn't save the pictures." (`SAVE_FAILED`), so a disk problem is never cached by the dialog as "no cover". `store_failed` is checked before `unreachable`: a download that succeeded proves the network was up, so a save failure next to a 503 elsewhere is still `SAVE_FAILED`. The final `still_wanted` runs before both checks, so a store failure caused by supersession or a wipe becomes the superseded or wipe error instead. The round-robin order is the pure `moth_core::art_sources::round_robin`.

**Change cover.** Details tab -> Cover block (`get_cover_controls`: where the art comes from, and which actions
apply). `change_cover` -> `Option<LibraryChange>` (null when the dialog is closed; the dialog can stay open while a wipe starts, so the store step after the file is read runs inside the `writer::run` closure of `change_cover`, like `choose_cover`, and `store_picked` re-checks the wipe flag and the library before `set_custom`; `wiping.rs`'s source-scan test covers `store_picked` and asserts that `change_cover` calls `writer::run(`); `remove_custom_cover`;
`search_cover_options` and (only with a saved key, and only reading it after the wipe flag is checked) `search_sgdb_cover_options` -> `CoverSearchView`; `choose_cover(appid, source, index)`. Each change answers with the fresh
Library, the card, a toast and an undo token: `UndoEntry::Cover` holds the previous custom file's bytes (or none) and
undo restores it (`undo_change` emits `covers-changed` for it). The webview refreshes its cover map on
`covers-changed` and bumps the shell revision (`onCoverUrlsRefreshed`).

**Honesty.** `get_art_report` -> "Art: N of M games have covers . K use the generated placeholder" under the
Stores section of Settings (a Steam game with no file yet counts: its CDN address is its cover).

**Smoke.** `cargo run --example art_smoke_test -- <library.sqlite3>` copies the database into a scratch dir, seeds a
synthetic art folder the way a synced library looks, and prints the plan with the lookup on and off, the cover
map and the Settings line. It makes no network request. (`covers_smoke_test` still downloads real Steam covers.)

## Verification

`cargo test` covers `planner`/`stats` (99 cases) but nothing exercises
`views`/`commands` as unit tests — they're thin glue over already-tested
pure functions, and correctness there is really "does it read the right
columns and shape the JSON right," which a `#[test]` fixture doesn't
catch as well as running it against real data does. Two passes instead:

- `cargo run --example smoke_test` ran every `views::build_*` function against a scratch copy of the
  real data and printed headline numbers. It was removed in Phase 11a along with those builders;
  `tonight_smoke_test`, `year_smoke_test`, `library_smoke_test` and `rewind_view_smoke_test` do the
  same job for the typed views.
- `cargo tauri dev` was run to confirm the app builds and launches: the
  process stays alive, spawns `WebKitNetworkProcess`/`WebKitWebProcess`
  children, and keeps executing on the expected 15s watch-status-poll
  cadence for several minutes with no panic in the log. That's strong
  process-level evidence the webview loaded a page and is running the
  rewritten JS. Screenshot tooling in the sandbox this ran in captured
  the host desktop, not the app window (GUI apps here appear to render
  to a display the coding session can't screenshot), so the actual
  click-through happened separately, outside that sandbox: confirmed
  working (Profile/Library/Plan load, navigation between all four pages
  including opening a game detail card works). Visual styling is
  Phase 6's job, not Phase 3's — the pages are unstyled on purpose at
  this point in the plan.

## Session watcher (`src/watch/`)

Ports `watch.py`'s poll loop to `sysinfo`, same 10s poll interval, same
`MIN_SESSION_SECONDS` (60s, discard floor) / `LONG_SESSION_HOURS` (6h,
flag-not-truncate) constants. `sysinfo::System` replaces the Python
version's Linux-only `/proc` reader for both the running-process list
*and* parent-pid walking (`focused_appid`'s ancestry walk used to shell
out to reading `/proc/<pid>/stat` by hand) — a real, if partial,
cross-platform win MOTH_SPEC.md flagged as a stretch goal: process
matching now works on whatever `sysinfo` supports, though active-window
focus detection was X11-only then (see "Focus backends" below for the current state).

Two things load-bearing for correctness that weren't obvious up front:

- **`sleep`-based test processes can lose everything after the command
  name.** A shell exec-optimization (`sh -c "sleep 30 # marker"` gets
  tail-call-replaced by the shell with plain `sleep 30`, silently
  dropping the trailing comment) broke `watch_smoke_test.rs`'s first
  attempt at faking a "game" process — the marker text disappeared from
  `/proc/<pid>/cmdline` before the watcher ever polled. Fixed by giving
  the shell two commands (`sleep 90; : # marker`) so it can't
  exec-replace itself away.
- **(Superseded, A59, 2026-10-21.)** Phase 4 wrote watcher events to JSONL files, not the SQLite
  `events` table. Both are gone: the JSONL writers and the `events` table were removed, and every
  session write now appends to `event_log` (see "Session events" and "JSONL event log removed").

**Wired to start automatically in `lib.rs`'s `setup()`.** `watch::spawn`
runs on launch; `RunEvent::Exit` calls `WatchHandle::stop()`, which ends the
live session cleanly instead of orphaning it.

**The wait between polls.** `sleep_checking_stop` parks the watcher's own thread until the next poll is due, and
`WatchHandle` unparks it when it sets the stop flag (`Running::ask_to_stop`). An idle watcher wakes once per poll (every
10 s) and a stop, pause or restart is seen at once. Until performance pass nine it slept in 500 ms steps to look at the
flag: two wakeups a second, and up to half a second before a stop was seen. Both waits (between polls, and the
supervisor's wait before a restart) run on the watcher thread, which is the thread the handle unparks.

**Debug console.** `WatchDebug` (a rolling log plus a per-poll snapshot:
processes scanned, tracked-game matches with their raw cmdline,
unrecognized `game_roots` processes, the live session, current focus) lives
behind `get_watch_debug`. Each poll is `Poller::poll`.

**CPU tie-break (`moth_core::live_busy`, `watch::game_cpu_scores`).** When the focused window can't
be read (Wayland) or isn't one of the running games, and more than one tracked game is running, the
live session used to start on the alphabetically first appid, so a launcher process that matched
another game (Witcher 3's pre-launcher, the Epic launcher) could win over the game actually being
played. Now `Poller::poll` sums `sysinfo`'s `cpu_usage` per game (each process counts for its nearest
mapped ancestor, the same walk the focus lookup uses, so child processes add up) and
`busiest_game` names a game only if it is at least `BUSY_FLOOR_PCT` (3 % of one core) and
`BUSY_LEAD_RATIO` (2x) the runner-up; otherwise nothing is decided and the alphabetical fallback
stays. The winner is passed as the `focused` hint only when there is no real focus, so a real focus
always wins. No extra hysteresis: the 6-poll `FOCUS_SWITCH_POLLS` hold in `live.rs` already stops a
hint that flickers between a game and nothing from switching a running session. The debug snapshot
shows `tie_break` and `cpu_scores`. Limits: it measures CPU, not GPU, so a GPU-bound game with a
quiet CPU can look idle; a game sitting at a menu may look idle too; and a launcher burning CPU
(shader compile, updating) can still win briefly. `cpu_usage` is a delta between two refreshes, so
the first poll after start has no data and decides nothing.

## Flatpak: host processes and starts (`src/flatpak.rs`, 2026-12-12)

Inside a Flatpak sandbox (`/.flatpak-info` exists or `FLATPAK_ID` is set, read once) `/proc` is the sandbox's own
process namespace: no game is visible, and a program Moth starts runs inside the sandbox. Outside a sandbox none
of this runs and nothing is spawned; `sysinfo` reads processes exactly as before.

- **Snapshot type.** The watcher, the launcher's follow logic and remote play read processes through
  `watch::Procs` (pid to `Proc`: parent, user, CPU, name, executable name, command line, environment entries).
  Outside a sandbox `refresh_processes` refreshes the same `sysinfo::System` with the same `process_refresh`
  kind and copies each process into a `Proc`; `env` is `None`, so the start marker is read from
  `/proc/<pid>/environ` only when asked, as before.
- **Host scan.** Inside, `refresh_processes` runs one `flatpak-spawn --host sh -c <fixed script>` per poll: two
  `ps -e` lists (pid, ppid, uid, %CPU, name; pid, args) and one `grep -z` over `/proc/[0-9]*/environ` for
  `MOTH_LAUNCH=` and `WINEPREFIX=` entries. The script is a constant (no value from Moth or a game is put in
  it). It is read under a 5 s timeout (the child is killed after) and an 8 MiB cap (`bounded::PAGE`); a read
  that fails, times out, overflows or lacks either section marker is no snapshot, logged once per poll, and
  the poll sees no processes. Every host process carries `env: Some(..)`, so a host pid is never looked up in
  the sandbox's `/proc`. Differences from `sysinfo`: %CPU is `ps`'s lifetime average, not the delta between
  two polls, so the CPU tie-break is weaker; there is no executable path, so helpers are known by name only;
  a kernel thread's command line is its name.
- **Starts.** `launcher::start` builds the same command and, inside a sandbox, hands it to
  `flatpak::host_command`: `flatpak-spawn --host --directory=<working dir> --env=K=V… <program> <args…>`, each
  a separate argument, no shell. The marker travels as `--env=MOTH_LAUNCH=<token>`, so the host scan finds
  the game's processes by it. The root pid is a sandbox pid with no meaning on the host, so it is recorded as
  `u32::MAX` and the game is followed by its marker and Wine prefix only. `flatpak-spawn` waits for the host
  program, so the failed-start window works unchanged. Store starts use links (`outer_env::open_url`) and go
  through the desktop portal.
- **Lookups.** Inside, `proton_run::find_program` (`umu-run`, `gamemoderun`, emulators, streaming apps, `flatpak`,
  Ludusavi) asks the host with one fixed `sh -c` script through `flatpak-spawn --host`: `command -v` over the
  host's `PATH` plus `~/.local/bin`, accepted only as an absolute, executable regular file. `launcher::facts`
  resolves a program, an emulator, a working directory and the game's folder with `realpath -e` plus
  `test -f`/`-d` on the host (`flatpak::host_resolve`), so a game folder outside the sandbox's read-only folders
  passes the folder check; the Flatpak-installed test for emulators and streaming apps is `test -d` on the host
  (`flatpak::is_dir`). The script is a constant; the name or path is always a separate argument (`$1`, `$2`),
  never part of the script text. `umu-run --version` runs through `host_command`. One `flatpak-spawn` per
  lookup, no cache and no timeout. Outside a sandbox these functions read the local file system as before.
- **Not covered yet.** Proton builds are still listed from the sandbox's file system (`proton_roots`), and the
  Windows/macOS install paths of streaming apps are not asked of the host (they do not exist on Linux).

## Watcher supervisor (`src/watch_supervisor.rs`, `src/watch_log.rs`, `src/watch_health.rs`, `moth-core/src/watcher_health.rs`)

Found 2026-10-14: the watcher thread ended on its first error and nothing brought it back. Moth kept
running, `watch_status.json` stopped updating, the installed app's stderr went to `/dev/null`, and
Nenad played a whole evening unrecorded. Every `?` in `watch::run` was a way for that to happen
again: the Lutris `pga.db` or a Heroic JSON read while its owner was writing, a half-written
`watch_status.json`, a database error. So the rule now is that **the watcher does not stay dead and
does not die quietly**.

- **Supervisor.** `watch::spawn`'s thread runs `supervise`, which calls `run` under `catch_unwind`.
  When `run` returns an error or panics, the reason is recorded and `run` starts again after 5 s,
  15 s, 1 min, then every 5 min (`moth_core::watcher_health::backoff_secs`). A run that lasted
  2 minutes counts as stable and restarts the schedule. A stop request (quit, backup, wipe) ends
  supervision with health `stopped`, not `failed`.
- **Restart and the old thread.** `WatchHandle::restart` waits up to 3 s for the old thread; if it is
  still busy (slow scan, locked database) it is kept as the handle's watcher (`heal_after_refused_restart`, run in the background by the command, starts the new one as soon as it ends), nothing is started beside
  it (two pollers would race on the live session, and the old one's `finish` would end the new
  session), and the Restart button answers "still stopping, try again". `running` is held only for an
  instant (a separate `lifecycle` lock serialises stop/resume/restart), and `restart_watcher` is an
  async command on a blocking thread: the old watcher's last health report refreshes the tray, which
  waits for the main thread, so a sync command joining on the main thread stalled both for 3 s.
- **Config and heartbeat errors.** A failing `config.json` read keeps the last good `game_roots`
  (none before one; noted once per message) and a failing `watch_status.json` write is counted in
  `WatchDebug::heartbeat_failures` and logged on the first and every 30th, neither fails the poll. Six failed writes in a row turn the watcher-health notice on until one works: `WatcherHealth.status_file_failures` keeps the count, and `watcher_health::notice` / `detecting` word it in the reader's language when they are shown ("couldn't save its status file {} times in a row", a `tr_plural`), since the watcher has no language; the problem report's watcher line adds `status_file_failures=N`, as that state has no error text; recovery trusts the process list over an old heartbeat (a running game is never ended).
  Empty `known_dirs` entries are skipped (an empty prefix matches every command line).
- **Fewer fatal errors.** Inside `run`, only a database failure on startup is fatal. Reading the
  launchers' game lists, the previous status file and the `watcher_start` event are logged and
  skipped (the same launcher error is logged once, not every 10 s). A poll may fail twice; the third
  failure in a row ends the run so the supervisor reopens the database.
- **Where a failure is recorded.** (1) The in-app debug log (`WatchDebug`); (2) `logs/watcher.log`
  under the app folder (`repo_root/logs`, next to Tauri's own `logs/`), written in release builds
  too, capped at 256 KiB with one rotated copy `watcher.log.1`. It carries only what the debug
  console already shows (start, stop, error, session start/end by appid), never command lines;
  (3) `error` in `watch_status.json` (the status file is rewritten with no open sessions and the
  reason); (4) stderr, as before; (5) `WatcherHealth` (`starting | running | failed | stopped`, the
  one-line error, seconds until the retry, restart count) kept in `WatchDebug` and, in the real
  app only, published to `watch_health::current()` for the Settings view and the tray.
- **Where it is shown.** The Needs-you inbox gets "Recording isn't running" with the reason and a
  Restart button (`get_watcher_notice` polled every 15 s by `useWatcherInbox`, which reads the language from the database only when there is a notice to word; `restart_watcher`
  runs `WatchHandle::restart`, which stops the old thread, waiting at most 3 s for a hung one, and
  launches a new one). Settings -> Tracking -> "Detect games automatically" carries an `alert`
  under the row ("Off right now: recording isn't running. <reason>" with Restart; or "Off: this
  switch is off ..."), so the row says what is really happening, not only what is stored. The tray
  tooltip says "Recording isn't running". All wording is in `moth-core::watcher_health`.
- **Tests and smoke binaries.** Smoke binaries and tests call
  `watch::spawn(.., None)`; they get the supervisor and the file log but never publish to the
  process-wide `watch_health` state.
- **`db::open` is single-flight.** The watcher thread, the cover filler and every UI command call
  `db::open`, which creates the schema and runs the v20 migration. On a fresh folder two threads
  both saw "no `profiles` table" and the loser failed with `table profiles already exists` (that
  is the error the packaging check printed as `watcher stopped: ...`). The create-and-migrate
  step now runs under a process-wide lock, and connections wait up to 10 s on a busy database.
- **Atomic JSON writes.** `json_io::write_json` writes `<file>.tmp` and renames it, and the app
  waits up to 3 s for the watcher's last write when quitting (`WatchHandle::stop_and_join_within`),
  so quitting cannot leave a truncated `watch_status.json` that every later read fails on.
- **Not done: a stalled (not dead) watcher.** A thread blocked forever is not detected; the
  status file going stale is what `live_status().alive` already shows. If that ever happens, add a
  heartbeat the supervisor checks.
- **Known limitation, unchanged.** When two tracked programs run and focus cannot be read
  (Wayland), the live session follows the first appid in sorted order, so a leftover launcher can
  win over the game being played.

## Recording (`moth-core/src/live.rs`, `src/live.rs`, `src/idle.rs`)

`MOTH_V20_SPEC.md` Phase 4 replaced "one open session per running game" with
v20's single live session. The rules are a pure state machine,
`moth_core::live::LiveState`, unit-tested with time passed in:

- **One live session.** If several tracked games run, the focused one wins
  when a session *starts*; after that it stays live until that game exits,
  so alt-tabbing never splits a night into pieces. A different running
  game only takes over once it has held focus for `FOCUS_SWITCH_POLLS`
  (6 polls of 10 s, about a minute) in a row; the streak lives in
  `LiveState.focus_streak`, which is persisted because every poll loads
  the state afresh, and the watcher doesn't emit `live-changed` for
  streak-only changes. Timers and paused sessions never switch on focus.
  Without focus tracking (Wayland) the first running game in appid order
  wins.
- **Stop sticks (PR #6 review).** "Stop and save" (`stop_by_user`) and a pause that runs out
  (`PausedTooLong`) on a session that follows a process put its followed appid in
  `LiveState.exit_blocked`; `start_detected` and the focus switch skip blocked games, and the block is
  lifted after `EXIT_SEEN_POLLS` (2) polls in a row that looked for games (detection on) and did not see it (so one missed process list does not release it, and polls with detection off change nothing).
  It is kept apart from `idle_blocked`, which any poll under the idle limit clears. Undo of a stop,
  starting that game on purpose, and turning Detect games on (except for a game Moth started itself that is still running) lift it. "Remove session" (`discard_by_user`, `live_discard`) ends a session the same way and blocks the same way, but keeps nothing: no row, no cloud-ended note, and its Undo is the stop's Undo. For a session that followed a process (not a timer, which nothing shows the store counted) the removed span is remembered in `removed_play` (`placement::note_removed`) and counts with the recorded sessions in the store-hours check, so the hours the store counted for it are not asked about in Needs you; the Undo deletes that row. It is local to the device and not in a backup. The tray has no Remove session because it has no Undo. The watcher's own stop blocks a paused session that follows a process (as sleep does); crash recovery does not
  block. `Slept` blocks only a paused session that follows a process: after sleep the paused game is
  not played again until it has exited, while a running game is wanted as a fresh session on wake.
- **Pause** stops the clock; resume adds the pause to `paused_secs`. A
  session paused for two hours ends on its own at the moment it was paused.
- **Idle:** with no input for the Settings idle limit (`idle_minutes`,
  default 45), a session that follows a process (detected or launched) ends at
  the last input, so the idle stretch isn't counted, and that game isn't picked
  up again until there's input. A timer is exempt, like it is from the sleep
  rule: it stands for play Moth can't see (a console, a by-hand game, a cloud
  service), which PC keyboard and mouse idleness says nothing about (the one
  exception to the sleep rule is a cloud timer, `ends_on_sleep`, below); ending it
  at the last input right after Play would have dropped the whole session as
  under a minute.
- **Timer:** Play on a game with no launcher URL, or one the watcher can't
  see running, starts a timer that only Stop ends; if the game later shows
  up as running, the timer becomes a detected session with its start kept.
- **Swap** ("Not this game?") moves the running session to another game
  without resetting its clock (README §10.1 and the prototype both just
  reassign the game of the one session). `Live.appid` is the game the time
  is credited to; `Live.process_key` remembers which running game a
  detected session follows once they differ, so the watcher keeps the
  session alive while the original process runs, ends it when that
  process exits (crediting the swapped-to game) and doesn't start a
  duplicate for the original. Converting to a timer instead was rejected:
  the session would no longer end when the game quits. Timers just change
  appid. Starting a timer ends whatever was live.
- Sessions under a minute are dropped, as before.

The state is persisted per user in `live_state` (JSON). The watcher thread
and the commands (`play`, `live_pause`, `live_resume`, `live_stop`,
`live_swap`, `pause_detection`, `resume_detection`) both change it through
`live::with_state`, which holds one process-wide lock around each
load-change-save, and `live::apply` is the single path for user actions
(the tray uses it too). Every change emits `live-changed` to the window and
refreshes the tray. `get_coming_back(appid)` (`coming_back.rs`) answers the "Welcome back" question for a game that just stopped recording: the latest tracked session of that game, ended within two hours, built by `moth_core::coming_back` (none under 10 minutes). `live_stop` goes through `live::stop_undoable` and answers `LiveStopped` (the status plus an undo token): the `UndoEntry::LiveStop` deletes the session the stop saved and puts the recording back paused at the stop time, and refuses (changing nothing) when another session is recording by then. The tray's Stop has no token. On quit the live session ends; at every watcher start (a crash, a supervisor restart, Settings Restart) `LiveState::end_if_gone_after_restart` ends it at the last heartbeat only when its process is gone: console and by-hand timers never; a cloud timer only when the heartbeat is older than a sleep gap; a detected or Moth-started session when its game is not running or the heartbeat is older than a sleep gap (the time Moth was not running is never counted, even if the game kept running; the next poll starts a fresh session for a running game, and the store-hours or player-data comparison raises the difference as a question); a Moth-started one when the launcher no longer finds it. The running list is the games matched by name or folder (whatever the detection switch says) plus `launcher::running_now` (after `launcher::forget_finished` on the poll's process snapshot, outside the live lock) and `launcher::awaiting` (Proton/umu starts still booting). After a crash it ends at
the watcher's last heartbeat, so a crash never counts the hours the app was down.

**Session row before event log.** A session that leaves the live state is also put in
`ended_pending` (its JSON) in the same SQLite transaction, `live::with_state_ending`. `persist_ended` then
writes the `sessions` row and removes the pending row in one savepoint (the JSONL event log that used to follow
was removed in A59; the session's event is now recorded through `session_events`). A failed save leaves the row pending; every poll and the watcher start run
`live::save_pending`, which saves what is waiting, once. A row is never given up on a count of polls: a failing
row is retried with a growing gap of polls (2, 4 ... 60, per watcher thread, in memory) while the others go on,
so a full disk or a read-only database for minutes only delays the save. Nothing nudges a start time any more
(P9): a session is saved with its own start and end, and nothing writes `ended_failed` now. The table and
`live::requeue_failed` stay only so rows an older version set aside move back to `ended_pending` at the next
watcher start. A repeated `persist_ended` finds a session already saved by `live::already_saved`, which matches
the exact appid, start and end; another device's session that starts at the same moment is a different session.
`session_start` logging is best-effort the same way.

**Poll cost.** Each 10 s poll reads only what changes cheaply: Lutris and Heroic are rescanned (and their
games written to the database) at most once a minute (`LAUNCHER_SCAN_EVERY`, failed reads included: a broken
launcher file waits its minute like a working one), `game_roots` come from `config.json` only when its modified
time changes (`GameRootsCache`), the switches and the idle limit are read once per poll (`PollSettings`), every
process's command line is built once for both the full and the trackable list (`process_lists`), and the
focused window is asked about only when several games run.
`game_root_key` finds a root in a command line case-insensitively by folding character by character, so
byte offsets of one string are never used in another (`İ` lower-cases to a longer sequence) and a root that
is absent never hides a later one.

**Play** (`commands::play`) asks the game's launcher to start it through
`moth_core::launch::launch_url` and `tauri_plugin_opener::open_url`: the
launcher that installed it wins (`lutris:rungame/<slug>`,
`heroic://launch?appName=<id>&runner=<gog|legendary>`, the query form
Heroic's `protocol.ts` parses), then the store: `steam://rungameid/<id>`,
Epic's `com.epicgames.launcher://apps/<id>?action=launch` on Windows, GOG
Galaxy's `goggalaxy://openGameView/<id>` on Windows (Galaxy has no launch
URL, so this opens the game's page), and Heroic on Linux for both.
Launcher info comes from discovery, stored in `game_launchers`.

**Play launches on TV too.** The Deck layout and a pad press used to send `launch: false` so Play only recorded; now that every store launches, no screen sends it. `play(appid, confirmed, launch)` still takes `launch: Option<bool>` (`false` opens nothing and only records) for callers that want a record-only start.

**Local days and DST.** Session times are stored as UTC-offset strings and
bucketed into local days/hours in the impure layer. `moth_core::stats` takes
any `chrono::TimeZone` (not one `FixedOffset`), and `views::local_tz()`
returns `chrono::Local`, so each session uses the offset in force when it
started; a single "today's offset" misfiled sessions from the other side of
a DST change. The pure crate stays free of the clock: the test zone in
`stats.rs` is a hand-written spring-forward zone.

## Idle detection (`src/idle.rs`)

The Wayland connection and its dispatch thread are one per process (`shared_or_start`; started again
only after the thread died), so a watcher restart does not add another pair.

`IdleMonitor::start` picks the first backend that works:

- **Wayland:** the `ext-idle-notify-v1` protocol (KWin, Mutter, wlroots).
  Version 2 is bound when the compositor offers it, using `get_input_idle_notification`, which counts
  input only: a running game holds an idle inhibitor, and the version 1 request honours inhibitors, so
  its idle event never fired and an overnight session never ended (wlroots 0.20). Compositors with
  version 1 only keep `get_idle_notification`.
  A background thread asks the compositor to report one minute without
  input; idle time is that minute plus the time since. KDE's
  `org.freedesktop.ScreenSaver.GetSessionIdleTime` answers "not supported"
  on Wayland, which is why this goes through the compositor instead.
  When the dispatch thread dies the monitor reports nothing and tries to connect again after 5 s, doubling to
  5 minutes (`Backoff`), instead of staying silent for the rest of the run.
- **X11:** the screensaver extension's `ms_since_user_input` (x11rb, pure
  Rust, no libxcb). A connection that stops answering is made again the same way (`Backoff`), and so is a
  display that was not there yet when Moth started (`Backend::reconnects`: an unavailable backend while
  `WAYLAND_DISPLAY` or `DISPLAY` is set).
- **Linux game pads:** pad input reaches neither the compositor nor the X screensaver, so play on a pad (Steam
  Deck, a couch PC) would read as idle. `idle::pads` opens `/dev/input/js*` non-blocking (looked for again every
  minute), drains the events each poll and counts a button press, or a stick or trigger that moved 6000 units
  from where it last counted, as input; the state a pad reports when opened and a resting stick's jitter do not
  count. The idle time is the smaller of the display's and the pads'. A pad the person can't read (no seat
  access) is simply not watched.
- **Windows:** `GetLastInputInfo`.

The card's Sessions tab says what the idle stop does, with this device's setting: "A session ends after 45 min
with no input." (`SessionsTab::idle_line`, from `idle_minutes` loaded in `library.rs`). It is left out on Android,
where nothing stops a session on idleness, and on a card with no sessions. The idle tail itself is never counted:
the session ends at the last input and `choice_gap` asks once whether the gap counts (2026-12-10).

With none available, idle stop simply never fires and the debug console
says why. `cargo run --example idle_smoke_test` prints which backend the
current session gets.

## Tray (`src/tray.rs`)

A native tray menu modelled on `Moth Tray.dc.html`: a status line
("Recording · Hades · since 20:14", "Watching for games", or detection
paused), Pause/Resume, Stop and save, This isn't the right game, Log missed
time, Open Moth, Pause detection for 1 hour, Quit Moth. The two items that
need a screen open the window and emit `tray-action` (`"swap"` or
`"log"`); the frontend turns those into the Swap and Log dialogs, and
`live-changed` into a data refresh (see `app/README.md`, Shell).
With a tray, closing the window hides it and recording carries on; without
one (no StatusNotifier host), closing quits as before.

The tray icon is a monochrome moth: white on a dark system theme, black on a
light one (unknown theme counts as dark, since most Linux and Windows panels
are). `tray::install` reads the main window's theme and `WindowEvent::ThemeChanged`
calls `tray::set_theme`, which swaps the icon; on failure it logs a warning and
keeps the old one. The PNGs are `src-tauri/icons/tray-{white,black}.png`
(44x44, embedded with `include_bytes!`), drawn from `branding/tray-*.svg` and
regenerated with
`rsvg-convert -w 44 -h 44 branding/tray-white.svg -o src-tauri/icons/tray-white.png`.
Limits: a Linux
panel that ignores the desktop theme can show the wrong shade, and there is no
override setting yet.

## Launcher discovery (`src/launchers.rs`)

New scope, not in the original handoff — not a port of anything Python does
today. Lutris and Heroic are launchers, not stores: they wrap GOG/Epic/Steam/
locally-installed games, but hand-configuring `game_roots`/`exe_paths` for
every game running under one is exactly the manual busywork the rest of this
app exists to avoid. `sync_launchers` (in `watch.rs`, run once at watcher
startup and again every poll loop so newly-installed games get picked up
without a restart) reads both launchers' own install records and writes
straight into `exe_paths` / the new `game_dirs` table / `local_games` — no
user action needed.

- **Lutris** (`~/.local/share/lutris/pga.db`, opened read-only): verified
  against a real database on the dev machine (2026-08-24), not guessed at.
  Its `service`/`service_id` columns map directly onto the existing appid
  namespace — `service='gog'` → `gog:{service_id}`, `service='steam'` →
  bare `{service_id}`; rows with no `service` (Wine/native games with no
  cloud connector, e.g. a manually-added game or a miHoYo/STOVE-style
  launcher) become `local:{slug}`, same convention `local_games.json` uses
  today. Wine games rarely have a clean `executable` field (Lutris invokes
  them through its own runner config, not a plain path Moth can shell out
  to) but always have an install `directory` — that's what `game_dirs` and
  `watch::match_by_directory` are for: a second matching mode alongside the
  existing exe-basename one, for games only identifiable by "something is
  running under this install folder."
- **Excludes the launcher wrapper itself.** Running the actual Epic Games
  Store client under Wine (as this dev setup does) shows up as its own
  Lutris entry — a fake "game" whose directory is the Wine prefix, not
  something you can play. `sync_launchers` skips any Lutris directory
  matching `config.json`'s `epic_wine_prefix`, so it doesn't get registered
  as a phantom `local:` entry. Verified against this repo's own config.
- **Doesn't change Epic detection.** Epic games run through that same Wine
  prefix aren't individually visible in Lutris's database at all (Lutris
  only sees the launcher, not what's installed inside it) — Epic discovery
  still depends entirely on Phase 5's `LauncherInstalled.dat` + Epic Web API
  port, untouched by this addition.
- **Heroic** (`~/.config/heroic/legendaryConfig/legendary/installed.json`
  for Epic, `~/.config/heroic/gog_store/installed.json` for GOG): built
  against Heroic's documented config layout, but **no live Heroic library
  existed on the dev machine to verify field names against** — lower
  confidence than the Lutris reader until someone actually running Heroic
  confirms it against real data.

## Fetch (Steam/GOG/Epic) (`src/fetch/`)

Files: `mod.rs` (`traced`, the shared HTTP clients, `scrub`, `library_body`, `read_map` and the re-exports callers use),
`steam.rs` (owned games, profile), `auth.rs` (GOG/Epic sign-in and token refresh), `gog.rs` (GOG library and
achievements), `epic.rs` (Epic install manifest, library and catalog), `appdetails.rs` (Steam appdetails: genres,
release dates, failure back-off, 429 pause), `art.rs` (Steam and Epic store art), `tests.rs`.

> Phase 12 moved the library orchestration to `library_update.rs`/`sync.rs` and Steam achievements to `steam_stats.rs`; the notes below on `update_library`, `fetch_achievements` and `sync_library` are the port history. Current behaviour: "Background sync, rarity and health chips" at the end of this file.

Phase 5, in progress -- `fetch.py` is 914 lines covering Steam, GOG, Epic,
HLTB, genres, achievements, art caching, profile identity, and currency
rates, so it's being ported in slices rather than one pass. Everything
except HLTB is done. HLTB is a deliberate stop: see the note at the end
of this section.

- Steam's `libraryfolders.vdf`/`appmanifest_*.acf` are read by `installed_scan.rs` through the
  `vdf` parser in `moth-core` (the Python regex-tokenizer port is gone); the readers are
  local-file-only, no network, no auth, like `launchers.rs`'s Lutris/Heroic readers.
- `fetch_owned_games`/`fetch_gog_library`/`fetch_epic_library` use
  `reqwest::blocking` rather than pulling in an async runtime -- nothing
  else in this codebase is async, and this is a once-a-week batch call,
  not something needing concurrency.
- `gog_refresh`/`epic_refresh` exchange a stored refresh token for a
  fresh access token. `Ok(None)` means "never logged in", a wipe is running,
  or the store rejected the token (400/401), which callers treat as an
  expired login; a transport failure or any other status is an `Err` and is
  never reported as expired. Each store's refresh runs under its own mutex
  (`GOG_REFRESH`, `EPIC_REFRESH`) from reading the saved sign-in to saving
  the new one, because Epic's refresh tokens rotate and a second concurrent
  refresh with the old token gets a 400 that would look like an expiry.
  A Disconnect and a new sign-in (`gog_login`/`epic_login`) both take
  `STORE_LOGINS` and bump a generation kept per data folder and store
  (`disconnect::generation`, the `GENERATIONS` map); a Disconnect bumps it
  only once the token file is gone, so one that failed (a locked keychain)
  discards nothing. An Epic sign-in also clears `epic_state`, best effort: it
  opens the database before taking `STORE_LOGINS` and a failed open or clear is
  logged, not an error, because Epic has already spent the one-time code. A
  refresh reads the generation and the saved sign-in together under
  `STORE_LOGINS`, re-checks the generation before saving, and hands the
  generation it read back with the token (`fetch::Refresh`); a refresh that a
  newer sign-in overtook reports `Moved`, which the library read treats as
  "not read", not as a failure. Each `StoreLibrary` and each
  `LibraryUpdate.auths` entry carries that per-read generation, so a first
  sign-in landing after the sync began is not mistaken for a disconnect. The
  library merge and the sync's `forget_disconnected` step, under
  `STORE_LOGINS`, drop a read or refreshed sign-in whose generation moved
  before the wishlist, GOG achievements and Epic art steps.
  The wishlist step takes the owned set from the linked SteamID's bucket even
  while Steam is paused or has no key.
- `epic_installed_dirs`/`epic_installed_ids` read
  `LauncherInstalled.dat` straight from the configured Wine prefix, no
  auth, no network -- same role as `launchers.rs`'s local discovery, just
  Epic's own manifest format instead of Lutris/Heroic's.
- **Verified against real data on the dev machine** (2026-08-24): Steam
  -- 6 installed games across two library folders, 73 owned games with
  live playtime from `GetOwnedGames`. Epic -- the real
  `LauncherInstalled.dat` in this machine's `epic_wine_prefix` correctly
  resolved to one installed game, the real stored refresh token
  successfully exchanged for a new access token (and, since Epic rotates
  refresh tokens on use, the stored one), and the resulting 102-game
  library came back with correct `epic:` namespacing and installed-status
  cross-checking. GOG has **no real auth data on this machine to verify
  against** (this account's GOG games run through Lutris's own
  integration, not this app's GOG connector) -- ported from the Python
  source faithfully but not live-tested.
- **`update_library` (the actual "sync my library" orchestrator) is wired
  in**, as the `sync_library` command. It composes Steam (required) +
  GOG/Epic (both optional, skipped gracefully if their auth files don't
  exist) into one `owned_games` write plus a same-day-replaced
  `library_snapshots` row, keyed by `store_account = steam_id` --
  matches the real migrated schema exactly (all three stores' appids
  share one account bucket, kept apart only by namespace prefix).
  A "Sync library" button in `profile.html`'s nav calls it, shows a
  brief syncing/synced/failed state on the button itself, and reloads
  the page's data on success -- deliberately minimal (no toast system,
  no progress bar) since visual polish is Phase 6's job, not this one's.
- **Verified against a scratch database** (`sync_library_smoke_test.rs`,
  never the real one) using the real Steam API: 73 real games written to
  `owned_games`, one `library_snapshots` row, and a second same-day run
  correctly replaced instead of duplicating it. GOG/Epic weren't
  exercised in *this* test (scratch data dir has no auth files, so both
  gracefully no-op) -- their live behavior was already separately proven
  in `fetch_smoke_test.rs`.
- (History: `fetch_rates` and the price half of this were removed in v20;
  the function is now `fetch_appdetails_cache`, genres and release dates
  only.) `fetch_genres_and_prices`/`fetch_rates` were ported and wired into
  `sync_library` too, run right after the library sync -- Steam's
  unofficial storefront `appdetails` endpoint (genres + regular,
  non-discounted price; Steam-only, `gog:`/`epic:` ids have nothing to
  look up there) and frankfurter.app's free ECB-rate mirror (currency
  conversion). Both write into files `bridge.rs` already had read
  support for (`genres.json`/`prices.json`/`rates.json`) since an
  earlier phase, so this closes that loop -- `stats::genre_mix`/
  `collection_worth` had the read side finished and nothing populating
  it until now. Verified live in the same scratch-DB smoke test: 3 real
  games' genres/prices fetched from Steam's real storefront API, 29
  currencies cached from the real frankfurter.app response.
- `fetch_achievements`/`fetch_gog_achievements` port the Steam +
  GOG achievement pattern exactly: a non-200 from Steam's endpoint
  usually means "no achievement schema for this game" (most non-story
  games), not a failure, so it's recorded as "no achievements" rather
  than retried forever. Both keep a short per-day unlock-count history
  (`push_history_entry`, same replace-not-duplicate logic as
  `library_snapshots`) so the planner can eventually tell "steadily
  unlocking things" apart from "hours climbing, nothing happening."
  `update_library` now returns the GOG/Epic auth tokens it already
  fetched, so achievements/art can reuse them instead of refreshing
  (and, for Epic, re-rotating) a second time in the same run.
- `fetch_art`/`fetch_epic_art` cache the library thumbnail (Steam no longer downloads `library_hero.jpg`: nothing read it; hero files already on disk stay) to
  `data_dir/art/`. Steam's art is a long-stable, undocumented CDN path
  by appid (every third-party Steam tool relies on it the same way);
  Epic has no such convention, so its art goes through the same
  catalog API `fetch_epic_library` already uses for titles, reading
  each item's `keyImages` in the order `EPIC_IMAGE_TYPES` (`fetch/epic.rs`): `DieselGameBoxTall` (the tall cover),
  `DieselGameBox` (a wider box shot), then `Thumbnail`. Checked against the real catalog answer, the first two are what
  entries carry; an earlier list (`StoreFrontTall`, `OfferImageTall`, `Thumbnail`) matched nothing and found no art. A 404 is recorded as a miss in the art index and asked again after
  `RETRY_MISS_AFTER_DAYS`; a 0-byte file is only an older marker of "nothing there" and is
  treated as settled when found.
- `fetch_profile` diverges from the Python original by necessity: the
  Python version writes a standalone `profile.json`; this port instead
  `UPDATE`s the SQLite `profiles` row's `display_name`/`avatar`
  (`repo::update_profile_identity`), since Phase 1's migration already
  moved that data into SQLite -- writing a parallel JSON file would
  just be a second, conflicting source of truth for the same fields.
- All of the above are wired into `sync_library`, in the same order
  Python's `fetch.py __main__` runs them (minus HLTB), using the same
  `*_limit_per_run` config fallback chain. **Verified against real
  APIs** in the same scratch-DB smoke test used for the earlier
  slices: 3 games' achievements fetched from Steam's real API, 2
  games' art (4 files) downloaded from Steam's real CDN, and the real
  account's actual display name + avatar fetched and written to the
  scratch database's `profiles` row.
## Lengths: when HowLongToBeat fails (2026-12-03, `src/hltb.rs`, `src/hltb_status.rs`, `moth-core/src/hltb_problem.rs`)

- A run names why it failed (`Problem`: refused 401/403, slow down 429, timed out, search address gone 404/405/410
  or empty for 25+ games with none found, any other failure). "This game isn't listed" is a normal answer and is
  never a problem.
- `hltb_status.json` in the data dir stores the problem, the first time, the number of failed runs in a row and
  the next try. The wait is 15 min, 1 h, 4 h, then 12 h (`wait_minutes`). A run that finds a length or an
  unlisted game clears it; a different problem restarts the schedule.
- A bot check (the site's "Client Challenge" page) is `Blocked`. On the home page Moth asks nothing more (no
  scripts, no token, no search); a search answered with a web page instead of JSON stops the run at once. The log
  line says "bot check". Moth never tries to get past it; the games keep their placeholders (never "not listed")
  and the stored problem waits for the usual schedule. A run that only met the bot check still stores the problem.
  Like a 429, a stored `Blocked` (bot check, 401 or 403) holds lookups in a store sync or manual Refresh until its
  retry time (`hltb_status::lookups_held`, Nenad 2026-12-11), so a Refresh doesn't ask a site that refuses Moth.
- `routines.rs` retries when the stored time has come (`sync::retry_lengths`), with no action from the person.
- The file names the Moth version that met the problem. After an update the wait is over at once (`hltb_status::load`),
  because the update may have fixed how Moth asks.
- A 429 ends the run at once (no further searches); its `Retry-After` (an hour by default) moves `retry_at`
  later when it is longer than the usual wait (`hltb_status::record_paused`), and a store sync looks nothing up
  while that wait stands (`hltb_status::lookups_held`; placeholders are still written), like Steam's appdetails pause.
- Endpoint discovery reads the home page once, tries its `_app-` bundles and then every other script, never
  fetches one twice, and resolves each `src` with `Url::join`, so an absolute CDN address is used as it is.
  The two regexes are compiled once (`OnceLock`) and the run uses one pooled client.
- Without a length a game has no date. There is no bundled length list (decision D1) and no guessed 10 h; every
  place says "No length yet" and offers typing the main story hours; since 0.1.3 Moth's relay fills lengths from
  IGDB without a key, so no place asks for a key any more (0.1.4; Settings › Prices & covers › IGDB keeps the key
  fields). Approved design, 2026-12-03:
  - Plan (desktop and phone Queue, TV Plan panel): `PlanView.no_length` ("N games have no length yet, so they
    aren't on the timeline.") as an amber strip with Type lengths. `PlanView.no_length_games`
    lists those queued games (name, "No length yet · Steam") for the "Type game lengths" dialog, which saves each
    typed time through `set_main_time`, as the card does.
  - The card: with no hours the main-story box is a column of its own: "No length yet", the reason
    (`Problem::game_note`: "HowLongToBeat refused the request. Moth uses IGDB meanwhile.") and the hours with Save.
  - Notifications (`get_hltb_notice`): "Game lengths can't be fetched", the reason and how many queued games wait
    for a length (counted from Plan's own view: "... Moth uses IGDB meanwhile; 3 games have no length."), with
    Type lengths. The dev fixture shows these with `?scene=no-length` (Plan) and
    `?cardScene=pentiment-no-length` (the card).
- First run: once lengths stop arriving, picks without one say "No length yet" instead of "Estimating…".

## Game lengths between devices (`src/lan_lengths.rs`, 2026-12-08)

A device looks up lengths only for its own store games, so a phone with no store connected had none for the games it
got from a PC. The `dates` exchange (`lan_dates.rs`) now carries them too: the asker says `lengths: true`, and the
answering device sends the lengths of its own store games (an older asker never says it, so it gets no frame it cannot
read; an older answerer sends none). The asker takes them only for games it knows: a missing length or a placeholder
is always filled, and a length already held changes only for a game it owns no store copy of, and only to a better one
(HowLongToBeat over IGDB, a sure match over one to review), so two devices with different numbers never flip it back
and forth. Only HowLongToBeat and IGDB rows are taken. Lengths of games a device does not own are not sent on.
A typed time is a synced preference and is not part of this.

A game with several copies shows the lengths of the first copy that has a main time (`moth-core/src/world.rs`
`timed`), with the length choice made on the game.

## Review round 169 (2026-12-08)

- Setup on a paired phone: `onboarding_done` syncs, so the PC's finished setup reaches a phone still on its own run.
  A run this device has shown a screen of (`first_run_shown:<user>` in `install`) stays due until it is finished here,
  which also lets Undo of Finish reopen it. Runs left open by 0.1.0 carry no mark and stay closed.
- Steam from local files with several accounts on the PC lists only games the picked account has played: the
  library cache is shared, so the rest cannot be attributed.
- GOG Galaxy and Heroic reads reach the library with no Steam link or store sign-in, and are skipped once the store
  is signed in. A read that lists under half the saved games of a store is laid over them.
- Adding a Steam key clears Steam's last successful read, so no counts show until the keyed read answers.
- The avatar is re-recorded at a sharper size only when this device chose it.

## HLTB (`src/hltb.rs`)

Ported, after initially being flagged as a deliberate gap (see the git
history on this section) -- `howlongtobeatpy` doesn't call a stable API,
it scrapes howlongtobeat.com's homepage for a `<script src>` bundle,
regex-extracts a `/api/...` search endpoint path that HLTB changes
periodically specifically to break scrapers, fetches a rotating auth
token, then POSTs with a randomized anti-bot user-agent. Ported
faithfully rather than approximated, in the same three-request shape as
the Python wrapper: `discover_search_endpoint` (scrape + regex-extract),
`fetch_auth_token`, then `search` (the actual POST). A small hardcoded
pool of realistic desktop-browser user-agent strings stands in for
`fake_useragent` -- no extra dependency for what's just anti-bot
variance, not real randomness.

- **Similarity scoring uses the `difflib` crate** (a Rust port of
  Python's own `difflib`), not a hand-rolled approximation -- the
  `CONFIDENCE_FLOOR` (0.85) threshold this whole feature hinges on is
  meaningless if the ratio calculation doesn't match Python's
  `SequenceMatcher.ratio()` bit-for-bit in behavior. Verified directly:
  `sequence_ratio`'s unit tests assert against real values computed
  from this repo's own Python venv (`files/.venv`), not assumed values
  -- e.g. `SequenceMatcher(None, "Hades", "Hades II").ratio()` really is
  `0.7692307692307693` in Python, and the Rust port matches to within
  f32 precision (irrelevant here since `fetch.py` itself rounds
  similarity to 2 decimals before using it).
- `similar()` also ports the query-number penalty exactly: if the query
  has a standalone number in it ("Hades 2") and the candidate doesn't
  contain that same number, similarity drops by 0.1 -- otherwise
  "Hades" and "Hades 2" would tie on pure text similarity alone.
- Writes land in the SQLite `hltb_times` table (`repo::upsert_hltb_time`),
  not a parallel `times.csv` -- Phase 1's migration already moved
  reads there (`repo::load_hltb_times`), so this closes the same kind
  of gap `fetch_profile` closed for `profiles`. Every appid missing an
  estimate gets at least a `needs_review` placeholder row up front,
  regardless of the run's `limit` -- matches `fetch.py`'s `blank_row`
  guarantee that the app always has *something* to show, not nothing,
  for games this run's budget doesn't reach.
- **Verified against the real, live howlongtobeat.com** (2026-08-24):
  a direct search for "Hades" correctly discovered the current search
  endpoint, fetched a working auth token, and returned 8 ranked
  results with the exact match scoring 1.00 and "Hades II" scoring
  meaningfully lower. Also verified through the full `sync_library`
  path in the scratch-DB smoke test: `fill_times` correctly wrote a
  `needs_review` placeholder row for all 73 games and a real looked-up
  estimate for the one game its bounded `limit` reached.
- Wired into `sync_library`, right after `update_library` -- same
  position as `fetch.py`'s `fill_times` call, same
  `lookup_limit_per_run` config value the Python original uses (HLTB
  has no separate `*_limit_per_run` key of its own).
- **Every game gets looked up (2026-10-15).** A hard 20-lookups-per-sync cap used to keep a big
  library from becoming hundreds of rapid requests, and the HashMap order meant the same arbitrary
  games were tried each time; GOG ended with 0 of 216 games timed. A sync now runs until it is done
  (an explicit `lookup_limit_per_run` is still honoured). What keeps that polite: one session setup
  per run, one request every `LOOKUP_PACE` (1.2 s, `hltb.rs`), games with play time or a finish first
  and then by name (`lookup_order`, so a run that is cut short did the games that matter), and a stop
  after `MAX_CONSECUTIVE_ERRORS` (5) failed requests in a row (the site refusing; a non-2xx answer
  counts as a failure, an empty result list does not). Cancel and a data wipe are read between
  requests through the sync `Gate`. The run writes one counts-only line to `logs/sync.log`
  (`hltb: 143 looked up, 120 found, 23 flagged, stopped after 5 errors`). Games HLTB cannot match
  keep their placeholder and are tried again on the next sync. Rows that already hold hours,
  manual corrections included, are never looked up or overwritten. Tests point `HltbEndpoints` at
  `stub_http` with no pace.
- **Endpoint discovery is capped and cancellable (2026-11-25).** The session setup (`establish_session_at`)
  reads the same `Gate` before the page, each script and the token request, so Cancel or a wipe stops it
  between requests (the run then looks nothing up). Over both passes it tries at most `MAX_SCRIPTS` (40)
  scripts and reads at most `MAX_SCRIPT_BYTES` (`bounded::LIBRARY`, 64 MiB) of them, each still at most
  `bounded::PAGE`; a spent cap ends discovery and the session falls back to the static search path, as a
  page without the endpoint already did. howlongtobeat.com's page lists about a dozen scripts, so a real
  setup reads as before; a changed or hostile page listing thousands can no longer hold the sync for
  minutes. A request already sent still runs to its 60 s timeout.

- **The whole search address counts (0.1.6).** The site's script now posts to `/api/search/site`. Discovery used to keep
  only the first part after `/api/`, which the site refuses (404 on `init`, 403 on the search), so every search failed.
  `extract_search_url` keeps the full path and skips `/api/error`.
- **PCGamingWiki names the page (0.1.6).** A Steam game without a stored `hltb_id` first asks PCGamingWiki
  (`api/appid.php?appid=`), whose article links the game's HowLongToBeat page, and Moth reads that page instead of
  searching by title. The page's name is compared with the game's, so a playtest that leads to the full game is flagged
  for review. No link means a normal search. One failed wiki request stops asking the wiki for the rest of the run.
- **GOG's own box (0.1.6, `fill_from_gog`).** GOG's store pages show HowLongToBeat times. Before the HowLongToBeat run, and
  also while its lookups are held, each `gog:` game without a HowLongToBeat main time reads its store page by product id.
  Same pace, order, limit and five-failures stop. The three times are stored as HowLongToBeat's. A page without
  them waits 7 days (`hltb_times.gog_checked_at`).

### IGDB after HowLongToBeat, then the person (`igdb.rs`, `igdb_key.rs`, `moth-core/src/igdb.rs`, 2026-11-14)

Time to beat has three sources, in this order of trust: a main-story time the person typed, then
HowLongToBeat, then IGDB.

- **Where a time came from.** `hltb_times.source` (schema step 22): no value is HowLongToBeat (every
  row before the step), `igdb` is IGDB. `moth_core::estimate::TimeSource` carries it to the card
  (`GameCard::time_source`, `CardGame::time_source`); `estimate::with_source` sets the estimate's
  `basis` line ("IGDB main story", "Main story time you typed"), and HowLongToBeat's estimate is the
  same as before. The card's sentence and its Details line name the source ("going by IGDB's main
  story", "Times from IGDB.", "Main story time typed by you.").
- **The person's own key.** Settings > Stores > Game lengths takes a Twitch developer
  Client ID and Secret (`IgdbKey.tsx`, laid out like the SteamGridDB key). `igdb_key.rs` mirrors
  `sgdb_key.rs`: format check (`moth_core::igdb::looks_valid`), one token call to Twitch (400, 401 or
  403 means the pair is wrong and it is not saved; a network failure saves it anyway), then one
  keychain entry `igdb_api_key` holding both as JSON. Delete-all removes it (`KEPT_IN_KEYCHAIN`,
  `delete_all.rs` FILES). Without a saved pair no IGDB or Twitch request is made.
- **Token.** Client credentials at `id.twitch.tv/oauth2/token`, the Client ID and Secret in the form
  body (never the URL). It is kept in memory (`TOKENS`) until five minutes before Twitch says it ends,
  and forgotten when IGDB answers 401/403 or the key is saved or removed. A lifetime too long for the
  clock to hold (an `expires_in` near `u64::MAX`, which panicked the sync thread when added to now) is
  used for that call and not kept. The cache is a field of
  `IgdbEndpoints` (`tokens`): `production()` points it at `TOKENS`, and each test gives its run a
  cache of its own, because the key tests clear the app-wide one whenever they save or remove a pair
  and a shared cache made the IGDB tests' "one token for the whole run" count flaky. Every IGDB call
  carries `Client-ID` and `Authorization: Bearer` as sensitive headers.
- **The run.** Right after HowLongToBeat's run in a sync (`sync.rs` `hltb` then `igdb`), every game
  still without a main time and without a typed one is looked up, in `hltb::lookup_order`, with the
  same `lookup_limit_per_run` and the same 1.2 s pace: by Steam appid first (`external_games`,
  `external_game_source = 1`), else by name (`games` search; the strict `lutris_match::best_match`
  rule, main names first, then alternative names, a tie is no answer), then `game_time_to_beats`
  (hastily, normally, completely in seconds: main, main + extras, 100%). A found game's row becomes
  IGDB's; a game IGDB does not know, or a failed call, leaves the row as it was (an IGDB answer with
  only the longer lengths does not replace HowLongToBeat's longer lengths either). A game answered
  without a main time waits 7 days (`hltb_times.igdb_checked_at`), so a run with a limit moves on
  instead of asking the same first games every time. A refused key
  stops the run at once; five failures in a row stop it too. One counts-only line goes to
  `logs/sync.log` (`igdb: 12 looked up, 9 found`).
- **Moth's relay for everyone without a key (0.1.3).** HowLongToBeat now answers with a
  bot check Moth never tries to pass, and almost nobody types a Twitch key, so the Cloudflare Worker
  (`worker/`, `POST /v1/lengths`, see `worker/README.md`) holds one Moth IGDB key and answers for
  everyone. `moth_core::igdb::RELAY_URL` is its address (`https://reports.getmoth.app/v1/lengths`). IGDB's
  terms allow free use for non-commercial work; Moth is free and open source and its themes are an
  optional thank-you, Nenad asked IGDB (partner@igdb.com) and switched it on. An empty address switches
  it off: a keyless run then returns before reading anything (`IgdbEndpoints::relay`, test
  `with_an_empty_relay_address_a_keyless_run_asks_nothing`). With an address and no saved key,
  `fill_times` asks the relay instead of Twitch and IGDB, under the same pause, gate, limit, pace,
  typed-time and five-failures rules, and the found times are stored as `igdb` rows like a keyed
  lookup's. A saved key always wins and the relay is not asked. One request per game: `{"name": ...}`
  (cut to `MAX_QUERY_CHARS`), plus `"steam": "<appid>"` only for a Steam appid (GOG, Epic and local ids
  never leave the device). IGDB's terms do not allow passing IGDB data on as-is through Moth's own
  API, so the relay matches the game itself (the same steps as the keyed `lookup`, the rule ported from
  `moth_core::igdb` and `lutris_match`) and answers only `{"lengths": {"main", "extra", "full"}}` in
  hours, or `{"lengths": null}`; `relay_lookup` reads that straight into `Lengths`, and an answer
  without `lengths` is unreadable (a failure, not a miss). The two copies of the rule run the same
  cases from `moth-core/testdata/name_match_cases.json` (`moth_core::igdb` tests and
  `worker/test/lengths.test.js`). IGDB also asks to be credited where its lengths show. The relay's 429 stops the run at once and no relay
  lookup is sent until its `Retry-After` (`fetch::retry_after_secs`: 1 s to 24 h, 1 h when missing)
  has passed; the wait is kept in memory (`RELAY_WAIT`, a field of `IgdbEndpoints` like `tokens`).
  Same https-only client, no redirects, 30 s timeout and 1 MiB cap as the IGDB calls.
- **HowLongToBeat stays first.** HowLongToBeat's run also asks again about every IGDB row, and a
  confident HowLongToBeat match with a main time replaces it; a flagged match or one without a main
  time leaves IGDB's times in place.
- **Safety.** https only (`https_only`, and a plain-http address is refused before sending), no
  redirects, a 30 s timeout and a 1 MiB cap on every answer, names stripped of quotes, backslashes and
  control characters before they go into a query, and nothing at all while Moth's manifest pauses
  `igdb` (`updates::remote_off`). Tests point `IgdbEndpoints` at `stub_http`; no test reaches Twitch
  or IGDB, so the live API shapes (notably `external_game_source`) are as documented, not tried.
- **Typed by the person.** When no source has a main time (and the game is not Endless or
  Finished), the card's Overview offers one box, labelled "Main story" (`Overview::main_time`,
  `MainTime` in `OverviewTab.tsx`); it stays offered, filled in, to change a typed time.
  `library_set_main_time` keeps the hours in `prefs_manual_times` on the primary copy
  (`library_ops::set_main_time`, more than 0 and at most 10,000 hours), which already syncs like the
  other per-game edits (`set_events/`) and is in backups. In `build_cards` a typed time wins: it is
  the main length, the longer lengths are dropped, the source is `Person`, and IGDB is not asked
  about the game.
- **Last good answer (2026-11-14).** A failed lookup writes nothing (HowLongToBeat and IGDB alike), a row
  with a main time is never asked again (an IGDB one only by HowLongToBeat, which replaces it only with a
  confident main time), and a HowLongToBeat match with no time at all now counts as no match instead of
  blanking a placeholder's longer lengths. Steam's appdetails refresh (`fetch::apply_appdetails_result`)
  keeps the genres, categories, platforms and DLC an entry had when a later answer leaves that field out
  (an answer that lists none is still believed). Already fine and unchanged: the GamesDB cache (a record is
  never asked again; a busy server marks nothing), Game Pass "Leaving soon" (a failed read keeps the last
  list, `game_pass.rs` test), release dates (kept unless an answer carries a new one), the Lutris genres and
  connector pictures (never dropped by an answer without them), and the ProtonDB hint, which is only a link
  and fetches nothing.
- **All three lengths on the card.** `Overview::lengths` (`game_card::overview::lengths`) lists the
  lengths that exist, main story, main + extras and 100% (IGDB's hastily, normally and completely),
  with the hours through `format::fh` and the source line; a typed time shows the main story alone.
  The labels are the existing "Main story", "main + extras" and "100%" keys; the card renders them in
  `Lengths` (`OverviewTab.tsx`) with the card's legend classes.

## Moth v2 additions (`MOTH_V2_SPEC.md` Phases 3–8)

> History. v20 removed this section's mood check-ins (`session_moods`,
> `pending_checkins`, Moth's read, "how it felt") and all money; see
> "v20 migration". The rest still stands.

Everything below is additive on top of the port this file otherwise documents — no schema change to
anything Phases 0–5 above already shipped, and `moth-core/src/planner.rs`/`moth-core/src/stats.rs` stay pure (`DESIGN.md`
§7–8: plain data in and out, no I/O, `today`/tz always an argument).

**New tables** (`src/db.rs`, additive `CREATE TABLE IF NOT EXISTS`/`ALTER TABLE`, same pattern as
`prefs_endless`/`prefs_hidden`):

- `session_moods (uuid, session_start, mood, note, recorded_at)` — one mood check-in per session,
  composite-keyed on `(uuid, session_start)`. Phase 5.
- `pending_checkins (uuid, session_start, appid, created_at)` — a queue of closed sessions still
  waiting on a check-in, drained by `repo::peek_pending_checkin`/`consume_pending_checkin`. Phase 5.
- `prefs_set_aside (uuid, appid, set_at)` — an explicit, user-set "set aside" that overrides
  `planner::game_state`'s derived `stalled`. Phase 4.
- `prefs_worth_noting (uuid, appid, kind, state)`, composite-keyed on `(uuid, appid, kind)` — per-game,
  per-prompt-kind dismissal/undo state for Sessions' "Worth noting" prompts. The frontend's map key is
  `"appid:kind"`; the Rust save path parses it with `rsplit_once(':')`, not `split_once`, since an
  appid can itself contain a colon (`gog:123`, `local:foo`). Phase 4.
- `prefs_wishlist_alerts (uuid, appid)` — per-game release-day alert opt-in. Phase 8.
- `prefs.week_start` — new column (`ensure_column`, `TEXT NOT NULL DEFAULT 'monday'`), `'monday'` or
  `'sunday'`. Phase 3.

**New cache file**: `files/data/release_dates.json` (`src/bridge.rs`/`src/fetch/appdetails.rs`), same
read-through-`bridge`/populate-through-`fetch` shape as `genres.json`/`prices.json`. Populated by
`fetch::fetch_genres_and_prices`'s existing Steam `appdetails` call (one more field off a call
already being made, not a new network round trip) and gated by `needs_release_date_fetch` on
"`coming_soon == false` and the cached string parses as a real calendar date" — not mere cache
presence, the same null-caching bug class `MOTH_SPEC.md` already paid for once. Phase 8.
Since 2026-11-07 the gate is once a day: a Steam game whose date is still ahead (or not a date yet) is asked again
when `fetched_at` is before today, because publishers move dates; one already out is never asked again.

**Finish by a release (2026-11-07).** `Prefs.plan_due_release` (table `plan_due_release`, synced like `plan_due`)
links a game's finish-by date to a wishlist game; `plan_due` still holds the effective day, so Plan, Late by and the
callout read it unchanged. `moth-core/src/finish_release.rs` is the pure part: `release_pick` (a date still ahead, or
no date yet since 2026-11-19), `set_release`, and `follow_releases`, which `finish_release::follow` runs right after the daily appdetails
fetch in `sync.rs`. A moved date updates `plan_due` and writes a row in the device-local `plan_due_moved`
(`from_day` stays the day the person last saw if it moves twice before they look; merge rule Drop). A release that
loses its date keeps the last day and the link; a release that is out, off the wishlist, or a typed date, ends the
link and leaves a plain date. `tonight_set_due_release(appid, releaseAppid | null)` sets or ends the link.
The bell row and the card's moved note say which store gave the new day, "From {}" with the store's Library name
(`Store::name`: "From Steam", "From GOG"; 2026-11-24, it always said "From Steam"). `plan_due_moved` keeps no store,
so `moved_notices` reads it from `release_dates.json` when the note is shown: the `source` `release_check` writes
(`gog` or `steam`), else Steam (the appdetails pass and the DLC radar ask Steam only).

**Undated goals (2026-11-19).** A goal or finish-by date can wait for a release that has no date yet (any store; see
"Release dates from every store"): `finish_release::release_pick` reads the stored text and `coming_soon` as a day
ahead, "no date yet" (nothing stored yet, "Coming soon", "Q1 2027") or out (refused: "That game has no release date
ahead yet."). An undated link is a `plan_due_release` row with no `plan_due` row, so Plan, Tonight, Late by and the
card have no day to be late or due by. `follow_releases` keeps such a link while the release is on the wishlist (or
a DLC Moth knows), gives it the release's day once one ahead is found (no "moved" note: there was no day to move from),
and ends it once the release is out or gone. The card's goal says "No date yet"; its "Before a release" list offers
undated releases as pickable (last); Tonight's goal reads "No date yet" with "before {release} · no date yet". The
toast is "Goal set. Moth checks for a release date every day." Several games can wait for one release:
`tonight_set_goal_before(appids, releaseAppid)` (`MothApi.setGoalBefore(appids: string[], releaseAppid)`) links each
game (once, never the release itself) and gives each its own goal, as one change with one undo step and one toast
("Goal set for {} game." / "Goals set for {} games.", or the no-date toast above); `plan_due_release` is per game, so
any number of games can share a release and each keeps its own day, goal and card. `dlc_releases` now also lists a Steam DLC still
"coming soon" with no date (`DlcRelease.day: None`), so it can be the release too.

**New pure functions** (`moth-core/src/planner.rs` unless noted, all unit tested):

| Function | What it does |
|---|---|
| `personal_estimate(games, target_appid) -> Option<PersonalEstimate>` | Predicts total/left/low/high hours for a game from the mean `played/hltb_main` pace factor over other finished games, narrowed to same-genre when ≥2 exist. Phase 1. |
| `score_tonight(games, slot_hours, going_dark_days) -> Vec<TonightPick>` | Ranks queued (plus, at short slots, endless) games against a chosen time slot into `Finish tonight`/`Relight it`/`Start fresh`/`Keep going`/`Quick hit`. Phase 4. |
| `apply_set_aside(state, last_played, set_aside_at) -> String` | Forces the derived state to `"stalled"` when a set-aside is newer than the last session (or the game was never played), never overriding `"beaten"`/`"endless"`. Phase 4. |
| `classify_archetype(input: &ArchetypeInput) -> Option<Archetype>` | Scores five candidate archetypes (Night Finisher, Completionist, Collector, Marathoner, Sprinter) from period shares, argmax with a fixed tie-break order. `None` below `ARCHETYPE_MIN_SESSIONS` (5) or with zero period hours. Phase 6. |
| `mood_breakdown(entries) -> MoodBreakdown` | Mix percentages and the top mood, honestly withheld below `MOOD_READ_MIN_COUNT` (3, shared with `moths_read`). Phase 6. |
| `moths_read(entries) -> Option<MothsRead>` | The game popup's "Moth's read": mood entries averaged to a 4–10 score, `None` below `MOOD_READ_MIN_COUNT`. Phase 5. |
| `release_status(raw_date, coming_soon, today) -> ReleaseStatus` | Turns a Steam `appdetails` release-date string into a chip (`Out now`/`Out tomorrow`/`Out <weekday>`/`In N weeks`/`Early`\|`Mid`\|`Late <year>`/`unknown`), via `parse_steam_release_date` (`"%b %d, %Y"` — Steam's `l=en` format, month-first, unpadded day). Phase 8. |
| `wishlist_taste_match_pct(genre_hours, game_genres) -> Option<f64>` | Reuses `stats::genre_mix`'s genre-hours model to score a wishlist game against the player's own taste; `None` (never a fabricated 0%) below `stats::GENRE_MIX_MIN_HOURS`. Phase 8. |
| `session_length_histogram(sessions) -> Vec<SessionBucket>` (`moth-core/src/stats.rs`) | Buckets sessions into 8 length bands (`<30m` … `5h+`) for Profile's Time tab and Overview's sessions drill-down. Phase 2. |

**`stats::WeekStart`** (`Monday`/`Sunday`, `moth-core/src/stats.rs`) is threaded as a plain argument through
every function that buckets by week (the Year, Rewind and week-picker code that remains; the old
`period_key`, `totals_by_period`, `records`, `busiest` and `milestones` in `stats.rs` were removed as dead),
all of which previously hardcoded Monday. It does **not** affect
`views::WEEKDAY_LABELS`/`busiest_weekday`, which report which calendar weekday is busiest, not which
day a week-bucket starts on. Phase 3.

**New commands** (`src/commands.rs`, all through the existing `mutate_and_respond` helper):
`set_session_mood`/`get_session_moods`/`get_pending_checkin`, `set_aside`, `set_worth_noting`,
`get_tonight(slot_hours)`, `get_sessions` (backed by a new `views::build_sessions`, deliberately not
running `compute_games`), `set_wishlist_alert`.

**New smoke-test bins** (`examples/`, same scratch-copy-only convention as `sync_library_smoke_test`
— never `files/data/moth.sqlite3` directly, since these phases add tables `db::open`'s migrations
would apply in place): `predict_smoke_test.rs`, `tonight_smoke_test.rs`, `mood_smoke_test.rs`,
`rewind_smoke_test.rs`, `settings_v2_smoke_test.rs`, `wishlist_smoke_test.rs`. (`predict_smoke_test.rs`
did not actually follow it until 2026-10-14; see "Smoke tests".)

## Install paths (`src/paths.rs`, `lib.rs::resolve_app_dirs`)

`lib.rs` used to bake `PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")`
into the binary at compile time, so an installed copy anywhere but this
checkout would read/write `<repo root>/files/data/`
instead of anything belonging to the machine it's installed on.

`resolve_app_dirs` branches on `cfg!(debug_assertions)`:

- **Debug builds** (`cargo tauri dev`, `cargo run`) use a separate, git-ignored
  dev root `<checkout>/.dev-app` (`paths::resolve_dev_dirs`), so
  `.dev-app/files/data` and `.dev-app/files/config.json`. It starts empty, so
  onboarding shows, and Delete all data in dev only ever touches it. The
  checkout's own `files/data` is not read or written (it stays as the backup).
  Opt in to a copy with `MOTH_DEV_COPY_FROM=<folder>` (a folder with the
  `files/data` layout, such as the checkout): it is copied in only while the dev
  data folder is empty, never over a populated one.
- **Release builds** resolve `tauri::Manager::path().app_data_dir()`
  (`~/.local/share/app.getmoth.moth` on Linux, `%APPDATA%\app.getmoth.moth` on
  Windows) as `repo_root`, with `repo_root/files/data` and
  `repo_root/files/config.json` mirroring the old checkout-relative layout so every
  `data_dir`/`repo_root` consumer needed no changes (`paths::resolve_installed_dirs`).
  The `art://` protocol handler reads `data_dir` from the managed `AppState` at
  request time. The identifier was `com.shone93.moth` until 2026-11-25; nothing reads the
  old `~/.local/share/com.shone93.moth` (or `%APPDATA%\com.shone93.moth`) folder, so data
  there is carried over by moving that folder to the new name before the first launch
  (`tests/app_id.rs` fails if the identifier changes again).

The installed path goes through `migrate_legacy_data` only when a legacy root is set
(`MOTH_LEGACY_REPO_ROOT`; an empty value counts as unset, `paths::legacy_root_from_env`; a debug build
without the variable falls back to the checkout). The dev path's opt-in copy does not use it. When a
copy runs it leaves a marker, `<root>/files/data_copied_from` (the source path). The shell reads it
with `get_data_copy_notice`, shows one Needs-you item "Moth copied your data
from <path>", and `dismiss_data_copy_notice` deletes the marker, so it shows once.

`paths::migrate_legacy_data` copies (never moves/deletes) the legacy
checkout's `files/data` and `files/config.json` into the new location the
first time it's empty — decision is `paths::should_migrate(new_populated,
legacy_exists)`, a pure function unit-tested directly. The copy itself is
also tested against scratch temp dirs (never the real `files/data/`),
including that a second run is a no-op once the new dir is populated.

Finding the legacy checkout at runtime is *not* `CARGO_MANIFEST_DIR` for a
Nix-built binary: Nix compiles in an ephemeral `/build/<hash>/source`
sandbox, so that env var bakes in a path that no longer exists once the
derivation is installed — it would never find real data to migrate.
`resolve_app_dirs` reads `MOTH_LEGACY_REPO_ROOT`. Only a debug build falls
back to the compile-time path; a release build (`paths::installed_roots`,
`release` is an argument so the decision is tested) migrates from the
variable alone, so a folder planted at the build machine's path on a shared PC
can never become the profile. If a release build cannot resolve `app_data_dir()`
it shows a dialog with the real error and exits (`single_instance::show_fatal`) instead of using a legacy folder as the data root.
`drive_sync::client_paths` follows the same rule: `google_client.json` comes
from the data folder, and from beside the source only in a debug build. On this machine, the
one-time migration from `<repo root>` therefore
needs the installed app's first launch run as
`MOTH_LEGACY_REPO_ROOT=<repo root> moth` (or that
exported in the shell that starts it) — after that first copy, the XDG
copy is populated and every later launch skips migration on its own.

`json_io::default_data_dir()` (used only by the `examples/` smoke tests, not
the shipped app binary) still resolves via `CARGO_MANIFEST_DIR` on purpose —
those are run by hand from a checkout, never installed. They read the checkout's
`files/data` through `common::Scratch` copies, which is unrelated to the dev root.

`flake.nix`'s `packages.moth`/`packages.default` first builds the React app
(`buildNpmPackage`, `npmDepsHash` pinned: regenerate with
`nix run --inputs-from . nixpkgs#prefetch-npm-deps -- app/package-lock.json` whenever
`app/package-lock.json` changes), copies its `dist` to `app/dist` in `postPatch`
so `generate_context!` embeds it, then builds the release binary with
`rustPlatform.buildRustPackage` (`cargoRoot`/`buildAndTestSubdir` = `src-tauri`,
`buildFeatures = ["tauri/custom-protocol"]` because plain `cargo build` does not
enable it the way `cargo tauri build` does). The wrapper adds the runtime libs and
exports `MOTH_LEGACY_REPO_ROOT=$HOME/Projects/moth/code` only when that folder has
`files/data` and the variable is not already set, so the first launch copies the
checkout's data once (never over a populated app-data dir) and a machine without it
starts onboarding. It installs a real `app.getmoth.moth.desktop` entry
(`makeDesktopItem`) and the icons. `nix run .#moth` or `nix build .#moth && result/bin/moth` work.
`src = self;` relies on `files/data/` and `files/config.json` being gitignored, and
any new source file needs `git add` before the build sees it, same as any flake.

**Windows.** CI's `windows-installer` job builds the frontend, then `cargo tauri build`
(tauri-cli from `cargo install`), and uploads the NSIS `.exe` and MSI as the
`moth-windows-installer` artifact. Unsigned (SmartScreen will warn) and untested on
real hardware. See `docs/CUTOVER.md`.

**Upgrade proof.** `tests/upgrade_v2.rs` builds a v2-shaped database, opens it through
`db::open`, and asserts the pre-v20 backup, the export, the v20 tables and that
Tonight, Library and Year build with the expected counts. `bin/cutover_smoke_test.rs`
does the same on a scratch copy of the real database (not in CI).


### Wrapper isolation (`flake.nix`, `isolation`)

The installed `moth` is a shell wrapper that must behave the same from the desktop entry, a plain
shell and this repo's dev shell. The dev shell exports `LD_LIBRARY_PATH`, `GST_PLUGIN_*`,
`GIO_EXTRA_MODULES` and `GDK_PIXBUF_MODULE_FILE` from another nixpkgs and glibc; inherited, they made
GTK lose GL and GStreamer fail on `GLIBC_2.43 not found`. So the wrapper:

- sets (does not prefix) `LD_LIBRARY_PATH` to the package's own libraries, then `/run/opengl-driver/lib`;
- unsets the GStreamer, GIO, pixbuf, GTK and GL search variables before wrapGAppsHook3's inner wrapper
  sets the package's own. Moth plays no audio or video, so no GStreamer plugins are provided;
- ships `glib-networking` (TLS for the webview's in-app store logins) and `libglvnd` + `mesa` for GL.
  The system's mesa under `/run/opengl-driver` was built against a newer glibc than this package and
  fails to load, so `__EGL_VENDOR_LIBRARY_DIRS` lists the package's mesa first and the NixOS driver
  directory second (proprietary drivers still work; the path is simply absent off NixOS);
- treats a first argument `update` / `--update` as `exec moth-update "$@"` (docs/UPDATING.md).

## Known scope gaps (flagged, not yet resolved)

*Written during the Python port and not rechecked since. `pending_matches` has moved into SQLite and the Phase 12 syncs filled in more tables; treat the list below as history and check `src/bridge.rs` before relying on it (2026-10-21).*

fetch.py's enrichment caches (`achievements.json`, `genres.json`,
`prices.json`, `epic_images.json`) and watch.py's runtime files
(`pending_matches.json`, `watch_status.json`, `rates.json`) are still
not in SQLite — `src/bridge.rs` reads them directly from
`files/data/*.json` in the meantime (`pending_matches.json` has since moved
into SQLite: see "Unmatched programs"), matching
app.py's own behavior exactly. Phase 4/5 replaces this with real tables
plus the fetch logic that populates them; `bridge.rs` is the bridge
until then, not a design fixed point.

## Tonight view (Phase 6a)

- `moth_core::tonight_view::build` turns plain data (`TonightInput`) into the typed `TonightView` the Tonight screen renders: header, hero, picks for all four slots, Up next, plan (via `plan::plan`/`timeline`), week tiles, release radar, "Also played lately", the "Worth noting" notes. `notes.rs` builds the notes from `ViewGame` data as v24's Tonight markup words them (one note per game; Just out for a wishlist game 0-3 days out and not queued, Near the end at 2.5h or less left, Going dark at 20-39 days quiet, Gone quiet from 40 days for queued games; live, played-today and finished or set-aside games are skipped; at most 12, the page shows 3). Dismissing a note is page state, not part of the view. `src-tauri/src/tonight.rs` only gathers data (games, sessions, prefs, live state, one clock read) and calls it. moth-core's `ts` feature (on for src-tauri tests) lets its view types export bindings.
- Depth lists for the v24 Tonight panels (2026-11-03): `RadarView.more` is the wishlist past the three radar items (upcoming by date, then already out, then undated as "TBA"; 12 at most) and `TonightView.lately` is the games played in the last 14 days but not yet this week, by hours, labelled "4.5h in 2 weeks" (12 at most). `PicksView.empty_note` and the radar subtitle ("Nothing wishlisted is coming soon.") carry the empty-state lines, and the overview `week_lead` says "Pick a cell to open its chapter." when the month has no play. "Worth noting" has no data yet.
- Quick log data (2026-11-04): `LogSessionView` now also carries `recent` (appids of the games played most recently, 8 at most, for the cover strip), `last_log` ("Same as last time": the latest session's game, device, length and moment, with `length_label` "1h 30m" and `when_label` "Yesterday, 20:14"; none before any session), `step_minutes` (15, the length stepper), `whens` (Now, Earlier today, Yesterday, Pick a day) and `GameChoice.devices` (devices the game was played on, most used first). `moth_core::world::log_session_view` fills them from `WorldData.sessions`.
- Every Tonight mutation (`tonight_*` commands) goes through `tonight::change`: load prefs, apply one edit, save, answer with `TonightChange { view, undo }` using the existing `UndoEntry::Prefs`. `undo_change(token)` undoes any such token and returns nothing; the caller refetches. `get_tonight` and `undo` stay for the old UI in `files/web/` until Phase 11.
- Up next shows only games that are not hidden, finished, dropped or set aside. `reorder_queue` moves a game among the shown ones and leaves the unshown entries of `prefs.selected` where they were. Adding a game clears its set-aside, dropped and finished marks, as the markup's `queueAdd` does.
- Night reminders live in `plan_reminders (uuid, day, appid)`, created with `CREATE TABLE IF NOT EXISTS` in `schema_v20::NEW_TABLES` (no change to `schema.sql`), round-tripped through `Prefs::plan_reminders`. `routines::check_plan_reminders` (called from both the desktop watcher and the cross-platform routines loop) fires a one-time notification (`plan_reminder:<day>:<appid>`) on the matching local day when `notify_free_nights` is on and the game is neither live nor already played that day.
- The hero's credits date is the plan item's end day (rounded up) when the game is in the plan, else today + left / per-lane hours.

## Library and game card (Phase 7a)

- **Where the rules live.** `moth-core` owns them: `status` (the seven statuses and their precedence), `copies`
  (one game across stores: stored `game_identity`, else same name ignoring case and punctuation; the first copy by
  store, Steam before GOG before Epic before Local, is the stable "primary"), `library_view` (tiles, band, facets,
  sort ranks, search text), `game_card`, `library_dialogs`. `library.rs` only gathers and groups; `library_ops.rs`
  are plain edits to `Prefs`; `library_commands.rs` are the commands.
- **Filtering and sorting are the screen's job, by comparing fields.** Each tile carries `filter_keys`, `shelves`,
  `stores`, `genres`, `time_bucket`, `search_text` (lower-case, built by `search::haystack`) and `ranks` (its place
  under each of the five sorts plus release order). Search is "every word is a substring of `search_text`"
  (`search::matches_haystack`), so it works per keystroke without a round trip. Counts and labels come from Rust.
- **Flags are read from every copy and written to all of them**; pin, finish-by, ownership, hour fix and Up next
  live on the primary copy.
- **Storage (additive).** `prefs_hour_fixes` (the card's "fix total hours"), `recon_ignored` and `shelves` now load
  into `Prefs` (`hour_fixes`, `recon_ignored`, `shelves`) so every change undoes through the existing
  `UndoEntry::Prefs`. `sessions.device/kind` are written by Log a session. `UndoEntry::Many` undoes a change that
  touched prefs and local games together (adding a game by name).
- **Store-hours check.** Moth's count for a copy is its first library snapshot (hours before Moth) plus
  sessions since (and the removed play the store counted) that began by the store's latest measured read of the copy (`WorldData.last_reads`, `placement::last_measured_reads`; the day's end for a read with no time), so play the store has not been read for yet is no mismatch; it leaves out the hour fix, because a checked copy
  shows the store's own minutes plus the fix (`data_io::played_hours`), so the fix is the person's, not Moth's
  mistake (Nenad, round 72). A game's first measured 0 is kept for the rest of its day (the planner's baseline), so a later same-day read is not recorded; when the app then holds more minutes than that row, the row is not taken as the latest read (`repo::last_measured_listings`) and the card counts all of the copy's sessions until the next day's read. Fixing up adds an `untracked` session ending at the store's latest read of the copy
  (`placement::store_read_end`; the end of that day for a read with no time, never in the future), and runs
  `reduce_placed_or_warn` after it. While the game has open Needs-you questions (`WorldData.pending_placements`,
  `Mismatch.held`) the card does not offer "Add": it points to Needs-you, and the command refuses, so the same hours are
  never answered twice (Nenad, round 73). Where Moth counts more than the store, the one button is "Keep Moth's":
  it stores the excess (`recon::excess_ignore_key`, minutes in `recon_ignored`) and the card stays quiet until that
  excess grows; an older ignore tied to the store value still works. There is no "Match Steam" (a checked copy already
  shows the store's own minutes plus the fix; existing fixes written by it are left as they are). Only Steam and Xbox are checked; GOG and Epic report playtime too but are left out (see "GOG and Epic play time").
- **`ranks`/`filter_keys` copy of Tonight's `queue_shown`:** `library::shown_queue` repeats the rule of
  `tonight::queue_shown` (hidden, finished, dropped and set-aside games are not in Up next) at the game level.
- **Smoke test:** `cargo run --example library_smoke_test`.

  While a session spans the store's last read (or its game is running now) the game gets no store-hours card: the store holds only part of that session, so a card would be false. Once the session has ended and a later read comes in, it is checked again (`world::play_spans_last_read`, Nenad: "Wait until session ends", round 62/74).
  Hours answered "Not play" count as explained: `placement::pending_and_left_out` takes them by game (`placement::left_out_remaining`: recorded play that arrives later explains them first, so only what is left of them counts; an answer whose interval is not among the snapshots counts in full) into `WorldParts.left_out_minutes`, and `world::store_hours_rows` adds them to Moth's figure, so after the answer the card closes and does not offer "Add N h" for those hours (Nenad, round 74, via `nenad-answers-2026-11-02.md`).
**Late-day play (`planner::find_gaps`).** Store snapshots are one per day, taken at some point in it, so a session
that starts after that day's snapshot sits on the earlier day while the store reports it in the next snapshot.
Whatever a span's recorded play on its last day exceeds the store's own rise by is carried into the next span for
that game, so the same hour is not offered again as untracked (seen with a 101 minute evening session). With read times the carry also covers a session that ran across the later read, however many reads it spans.

## Store-hours placement (Phase 8, `moth-core/src/placement.rs`, `src/placement.rs`)

Why it is shaped this way (Gate 1/2 of `MOTH_V20_SPEC.md`):

- **Cost (perf-opt, 2026-12-10).** Pending deltas are computed on every `World::load` (card, Library, Stats, Day sheet), so
  their cost matters. `planner::span_openings` groups sessions by game once per call, so each listing only walks its own
  game's sessions; it used to scan every session twice per listing (24k listings x 400 sessions on the real data). The
  filters and their order are unchanged, so the sums are the same. `Loaded::load_rows_pending` hands back the pending
  deltas `lost_play::bind` already needed, so `pending_and_left_out_in` and Settings' review counts do not work them out
  twice. `year::build_day` builds its input without the store-hours questions (`untracked`), because the Day sheet never
  shows them (pinned by `a_day_sheet_does_not_read_the_store_hours_questions`) and they cost a second placement load.

- **Moth asks before counting.** Store hours Moth's sessions don't explain come from
  `planner::find_gaps` (each game's consecutive listings, so a game's first listing is a baseline). They are
  *computed live*, never stored as "pending": a delta is pending exactly when it has no row in
  `store_deltas`. Rows exist only for answers (`placed` with the days as JSON, or `not_play`), keyed
  by (store_account, appid, from_at, to_at, status), so a later sync neither re-asks nor duplicates, and
  undo is "delete the row" of that kind (`UndoEntry::Placement` carries the `Answer`). A "Not play"
  extra and a later placed extra on the same sync day are never combined (`placement::combine` folds
  only answers of one kind): each keeps its own row and minutes, so the Not play hours stay counted as left out
  (Nenad, round 74, "Keep them separate").
- **Placed hours are `sessions` rows, kind `untracked`, source `store-hours`**, with real start/end,
  so they count everywhere. They are left out of the sessions that explain the *next* interval
  (`Loaded.recorded`), otherwise a placement on a sync day would be subtracted from both intervals
  touching that day. A sync day belongs to exactly one interval: `find_gaps` counts recorded play in
  (the game's previous listing, this one], and only an interval starting at the account's first snapshot also counts its baseline day.
- **A game first seen in a snapshot is a baseline too**, not just a store's first sync:
  `find_gaps` only compares a game with its own earlier minutes. Its lifetime hours before Moth saw it
  (a purchase, a free weekend, a family share) are not "untracked play", and offering them would ask
  about decades of history on every library addition; only growth after that is a question (pinned by
  `a_game_first_seen_in_a_snapshot_is_a_baseline...`).
- **Suggestions never overfill a day.** `placement::spread` takes each day's room (the longest stretch
  free of recorded play, up to now, at most 16 h: `SANE_DAY_MINUTES`), moves what a full day cannot take
  to days with room (quiet days first, then the rest of the interval) and returns what no day could
  hold as `left`. The question then reads "16h of 50h" and the dialog's existing check asks the person to choose
  days; `place_suggested` leaves such a delta in the inbox. A person can still type up to 24 h on a day.
- **Time zones are per instant.** `placement::Zone` (every chrono zone implements it; `Local` in the app)
  answers the offset at an instant and turns a wall-clock time into a stamp, so a day with a clock change
  keeps both offsets; a time that does not exist moves to the first moment that does, a repeated one takes
  the earlier. Sessions are read in the same zone (`Loaded::load_in`). Rows or day marks that cannot be read
  are left out and counted in the log (never their contents); a database error while placing suggested
  days stops the batch and is reported instead of counting as "still needs you".
- **Estimates and plans are normalised where built.** `Estimate::new` is the one constructor (low <= total <= high,
  nothing left below zero, including the "main + extras" and "done" steps). `plan::plan` bounds every day to
  `MAX_PLAN_DAYS` (a century), ignores NaN hours and dates, never lets a later game shorten a lane's busy time,
  and `duration_label` counts months once from two months on (12 months reads "1 year", never "2 years 12 months").
- **A deleted delta comes back.** An answer is *live* only while it stands: a `placed` answer whose
  sessions (source `store-hours`, same game, a day inside its interval) are all gone, because they
  were deleted or merged away, is void and its hours are pending again. This is worked out when the
  view is built (`placement::is_live`), not with triggers, so deleting through any path is covered.
  Moving a session out of its interval counts as deleting it; a session on a sync day shared by two
  intervals can keep either alive (known imprecision, never a double count).
- **Recorded play that comes in later takes its hours off a placed answer.** When a session that is not
  `store-hours` explains part of an interval a placed answer already covers (an offline device syncing in, a
  session added by hand, a console poll, a finished live session), the answer is cut by the excess and the
  hours count once. `placement::reductions` (moth-core, pure) works it out from the snapshots, the recorded
  sessions and the stored answers alone: per account, game and sync day, covered minus still-unexplained store
  minutes, hours left out as Not play first, then placed answers newest first, each taking the minutes from its
  latest day. `placement::reduce_placed` applies it: it shortens (or, at zero, deletes) the matching placed
  session without marking it edited, and updates (or, at zero, deletes) the stored answer. Because it is a
  function of the data, running it again, or after the sessions arrive in another order, changes nothing more,
  and every device that holds the answer lands on the same minutes. It runs after anything that brings recorded
  play in: a sync pass (`device_sync::finish`, released held events), a saved live session, a Year edit, a console
  reconcile and the phone usage import. An answer is left alone when any session it made was edited by the
  person (a session edited in Year carries `edited`), when a session it made is gone or moved, or when its
  interval can't be found among the snapshots (a disconnected store). Deleting the recorded play again
  brings the cut hours back as a new question, since the answer stays reduced.
- **A snapshot row says when and whether it was measured** (Nenad, 2026-10-31; schema step 13). `update_library`
  and the key-store read list every game the answer itself named (`StoreLibrary.listed`), so Arrivals and Year
  still see unplayed and unmeasured games, and write each as a `library_snapshot_games` row with `read_at` (the
  exact UTC time of the read) and `measured` (the minutes came from that read: `StoreLibrary.measured`, from
  `store_playtime::settle`; a GOG/Epic game kept after a failed playtime call, a public Steam entry without
  hours, an Xbox title without minutes are listed with `measured` false, except the unplayed games below). Nothing is written when no store
  answered (offline, private profile, expired sign-in, connector off, a read that listed no games).
  A same-day snapshot is merged per game (`repo::record_snapshot_read` replaces the day's rows of the games it
  is given and keeps the rest), so a Steam-only sync does not wipe GOG's rows of that day nor repeat GOG's saved
  minutes. `planner::span_openings` pairs each game with its last *measured* listing, skipping unmeasured rows.
  When both ends have a read time, a session counts in the span iff it began after the earlier read and no later than the later
  one, so a session that runs across a read is counted in the span it began in and its surplus (end-day sessions and any session running across the later read) is carried on; a game's first span also counts a session that ended after its first read, as no span closes there; play between the day's read and midnight is neither lost nor counted
  twice; rows saved before step 13 carry NULL `read_at` and `measured` 1 and use the account-level day rule
  (`first_day_counts`). The store-hours check starts each game from its own first measured listing (`repo::first_measured_listings`, one query per shown bucket), not from the bucket's or the account's first snapshot, and `release_cloud_games` recomputes the cloud bucket header when it moves games out (step 14 restores headers lost earlier). A first listing with a read time counts only the play that ended after that read (`FirstListing.at`, local time), except a first 0, which counts the sessions that ended within 7 days before it; one without (a row from before step 13) counts its whole day. The
  merge registry keeps the kept row's `read_at`/`measured` when two rows of the same key combine (minutes are
  summed); snapshots are not in the backup. `total_minutes` has no production reader and is to be dropped in a later step. An unmeasured listing never replaces a measured row of the same day. Rows from before step 13 may hold minutes a failed read carried over; they read as measured, so a span that starts at one can offer minutes Moth already recorded (Nenad can dismiss them). Unplayed games (Nenad, 2026-10-31): where a keyless-Steam answer carries hours for some games, a listed game without hours whose saved minutes are 0 is snapshotted as a measured 0 (`store_playtime::unplayed_unreported`); an Xbox title is a measured 0 only when OpenXBL answered it with an explicit `minutesPlayed: 0` (Nenad, round 67, until a real account confirms the response shape; `KeyRead.explicit_zero`, and an explicit 0 never lowers saved minutes), so its first untracked play is offered; an answer with no hours at all, a game with saved minutes or play Moth recorded (a kept or a removed session; the store may only lag), and GOG/Epic (a first play after 0 stays ignored) are unchanged. Answering "bought now" in Arrivals does the same for the game's first listing in each bucket that has not measured it, when that listing has zero minutes and the game has no recorded play (`arrivals::count_as_unplayed`; later listings stay unmeasured; earlier answers are not rewritten, and an answer that arrives by sync only marks the device it was given on). The store-hours check also counts the play the person removed (`removed_play`, loaded as `WorldData.removed_play`), as the planner and the unplayed rule do, so "Fix up" never adds removed hours back (Nenad, round 68); only up to the store's excess over the kept play, so a removed session the store never counted cannot make Moth higher than the store. A session whose minutes are not a plausible length of play (a peer's bad unit) is left out of `events::sessions::project` and an amendment to such a length is ignored, so `refresh`, `verify` and the views agree and nothing overflows; a Switch day total from a peer is capped at a day. A first reading of 0 holds the recorded play that ended within `ZERO_READING_LAG_DAYS` (7) before it, whenever this device learned of it (Nenad, round 67): older play (a hand-logged session for another device, a moved one, another Steam account) is not the store's, and real Steam play older than that shows as a gap to place. The planner counts it in the game's first span, the store-hours check for good. A game's first measured listing, when it is a 0, is not replaced by a later reading with minutes on the same day, so play in between is offered at the next read.
- **Hours that grow after an answer** (a later same-day sync raises the game's row in the day's snapshot) re-open for the extra minutes only, as a new question over the sync day alone
  (`from_at == to_at`, id `acct|appid|day|day`), leaving the answered part untouched. Answering
  that again merges into the stored row (`placement::combine`), and `UndoEntry::Placement` keeps the
  row it replaced so undo restores it.
- **"Moth ran" marks** (`moth_ran_days`, one row per local day) are written by the watcher's first
  poll each day. Pre-fill uses the days with no mark from the first mark on; before marks exist it
  uses days with no recorded play; if every day qualifies as busy, the whole interval is offered.
- **Inbox volume:** one Needs-you item per sync interval (all its games), not per game. The
  placement dialog walks the games of that sync one at a time, and "Use the suggested days" (on the
  item and in the dialog) places a whole sync, or everything, as one undo step. Deltas whose
  suggestion can't fit around recorded play stay in the inbox.
- **Default start:** the hour recorded (non-untracked) sessions most often start in, else 20:00,
  moved to the nearest free slot on each day. Placement never overlaps recorded play, ends before
  now and before midnight; per-day amounts must sum to the delta within a minute.
- `placement::delta_entries` (pending, placed and not-play deltas) is what the Year view's
  untracked-play slot lists; each `UntrackedRow` carries its sync's group key, so the UI opens that
  group's dialog directly. Pending rows ask "Choose the days"; answered rows (placed on N days, left
  out) are info and show only in the week their sync day falls in. `sync_library` reports `pending_placements`; the legacy
  `get_gaps` / `respond_to_gap` were removed in Phase 11a.

## Year view (Phase 8a, `moth-core/src/year_view/`, `src/year.rs`, `src/year_edit.rs`)

`get_nights_view(week)` is Tonight's Last 7 nights panel: `NightsView { sessions, top }`, a rolling seven days ending today (`week` 1 = the seven before, and so on; `year_view::sessions::build_rolling`)
(`SessionsView`) plus this week's palette (`top`, for the Week panel's day colours), built by `year_view::build_nights`
without the rest of Year. Tonight no longer fetches `YearView`; an edit still goes through `year_session_edit` and the
panel refetches its week.

`get_year_view(query)` builds the year card, Overview, Sessions and Time tabs in one `YearView`. `year.rs` loads a
library `World`, folds every session onto its game's primary copy (copies of one game add up), converts each
timestamp with the system zone (`chrono::Local`, so DST is per session) to local wall-clock time, and hands plain
data to `moth_core::year_view::build`; the pure side never sees a zone or a clock. `YearQuery` is the window
(`year` or `month`), `month` (months back, month window only), `chapter` (calendar month of the Overview chapter)
and `week` (weeks back for Sessions). Time and Sessions always read the calendar year, as the markup resets the
period segment off Overview.

Titles live only in Rewind (v21, Phase 13a): the Year card and Overview no longer carry them. `year_view::title_badges`
(`standing.rs`) still computes them, and `rewind_view` reads them for chapter 14 and the Streak keeper moment, so Rewind
output is unchanged. The card keeps the player type (`kind`).

Honest-data rules, all in `moth-core` (`facts.rs`):

- Year counts dated play only. Sessions with source `imported` (CSV import writes them ending at import time) have no
  real day or hour, so they are dropped from every Year number and chart.
- Charts start at the first recorded day; `watching_note` ("Moth has been watching since 13 Aug.") appears while the
  year has days before that. Months with no play are left out of the strip, chapters and the hours-by-month chart.
- "vs last year" (card delta chip, running-total line, month ticks) exists only when a session from before this
  calendar year exists and the same-date comparison is above zero.
- A finish counts only if `completed_at` is after `profiles.tracking_since`; setup finishes stay finished in the
  Library but are no Year finish (Rewind titles, month endings, the Finished stat, the player type).
- A game is "new" in a month only when it was first played then and Moth saw all of its lifetime hours.
- The Overview strip (redesign 2026-11-03, Nenad's answer): `OverviewView.heading` names it ("Year by year",
  "Month by month · 2026", "Week by week · September") and every `MonthCell` carries `kind` (`month`/`week`/`year`),
  `games`, `sessions`, `top3`, `peak_label` (biggest night), `range_label` ("September", "3–9 Nov", "2025"), `from`
  (first day, ISO), `partial` and `running` next to the old fields.
  - All time: one `year` cell per calendar year from the first recorded day to this year; a year with no play is a
    dim `empty` cell, so a gap shows. `month` is 0, `year` is set, `label` is "2025". `Chapter`/`ChapterNav` follow
    (kicker "Chapter 2 · 2025", titles say "year"), asked by `YearQuery.chapter` (0) + `chapter_year`; a chapter asked
    by a month alone falls back to the latest. The lead is "Your years, year by year" (empty with no play) and year
    cells carry no Rewind ref.
  - Month window: a `week` cell per week of the shown month in the person's week-start order (`week_starts_sunday`),
    cut at the month's edges (`partial`, in-month days only). A week still to come is an empty cell ("still to come"),
    the week holding today has `running` and is never lit (hours and bar yes, no cover), `fraction` is against the
    biggest week, none is `selected`, and none carries a Rewind ref. The chapter below stays the month's. The lead
    names the brightest week.
  - Year window: the current calendar year's twelve `month` cells, unchanged. Only `month` cells get a Rewind ref
    (`rewind_view::annotate_known`).
  (The milestone rows this note once described were removed in Phase 17.)
- The card is neutral while signed out: "You", no handle, `can_share: false`. `YearInput.display_name` exists for
  Phase 10; `year.rs` passes `None` on purpose.
- Hour-of-day spreads a sitting over the hours it covered (21:30 for 2h lights 21, 22 and 23), and `late_share` for
  titles and the type reads those buckets. Weekday averages divide by the weekdays since the first recorded day.

`SessionsView.untracked` lists the store-hours differences (`year.rs` maps `placement::delta_entries` to
`UntrackedIn`; the rows, their wording and the button label are built in `year_view/untracked.rs`).

The running session is `YearInput.live` (game, local start, minutes played so far, from the live state): `year_view`
adds it as one more session (id `LIVE_ID`, -1) before building, so the card, the week column, the charts and the
timeline include it. It is marked `SessionItem.live` and the timeline offers no edit tools for it until it is saved.

Chart footnotes ("how to read") are `foot` strings on the Time charts, built in `time.rs`; the last-year sentence is
added only when last-year data exists. Toast text for every mutation (`YearChange`, `LibraryChange`, `TonightChange`)
is the change's `toast`, built from the affected names and lengths in `moth-core/src/toasts.rs`.

Session edits are id-keyed (`year_session_edit`: edit, delete, split, merge, move, add) in one transaction, answer
with a `YearChange { view, toast, undo }`, and undo through `UndoEntry::SessionsById`, which deletes the rows the edit left
and re-inserts the originals under their own ids. Span, split and merge rules are pure (`moth-core/src/year_edit.rs`:
ends after it starts, not in the future, at most 24h; a merge adds played minutes, not the gap). The start-keyed
`commands::edit_session` (and the `repo::*_by_start` writers) were removed in Phase 11a.
A stored time that does not parse never panics an edit: `repo::session_by_id` reads an unreadable end as
none (so split and merge count the end as start plus minutes, as `load_sessions` already does), and a
session whose start can't be read is refused with "That session's start time can't be read, so it can
only be deleted."; edit, move and delete work on it.

`bin/year_smoke_test.rs` runs the view on a migrated scratch copy of the real database and prints every tab's key figures.

### Day sheet (2026-12-09, `year_view::build_day`, `get_day_sessions`)

Each dot of Stats › Overview › Day by day carries its `date` (`ProgressUnit.date`, only on a days strip).
`get_day_sessions(date)` answers that day's `DayLog` with the session being recorded, built by the same
`day_logs` as Stats › Sessions; a day without play answers an empty log, never an error.

## Time-left basis (2026-12-09, `moth-core/src/time_basis.rs`)

Audit findings S5 and S6 saw one game's time left differ between screens. `time_basis::left_at` is the one
formula the Queue, the Library (tile meta and the Least time left sort) and the Plan hero use: nothing once
every estimate is passed, otherwise total less play to a tenth of an hour. `time_basis::time_basis` names what
that number counts, `{hours, length, kind}` plus the chip's words: the length is the chosen one or the longer one
play has stepped up to (`pred_for`'s step), the source comes from `Estimate.source` (set by `with_source`).
`UpNextItem.basis` and `LibraryTile.basis` carry it wherever the line shows a time. The goal's "to go" keeps the
goal's own length on purpose. Which played hours feed the number still differs per screen (Tonight reads the copy,
Library the group); Moth Main's `world::merged_progress` unifies that, and once it lands `left_at` and
`time_basis` should be called with its estimate and played hours in `tonight_view::picks::up_next_view`,
`tonight_view::now::estimate_sentence` and `library_view::{left_hours, bar_label, meta_basis}`.

## Year view (Phase 8b: Games, Collection, Platforms, Taste)

The same `YearView` carries four more typed sections (`moth-core/src/year_view/{games,collection,platforms,taste}.rs`, shared
helpers in `shared.rs`). Every chart has a `key: KeyFigure` and a `note` built in Rust, and every section is `Option` so a
thin history renders nothing rather than zeros. Games, Collection and Taste read the calendar year; Platforms follows the
This year / This month segment (`platforms::build` gets the window's facts).

New inputs: `YearSession.store` (store of the copy actually played; copies fold onto the primary appid, so the store has
to ride along), and on `YearGame`: `stores`, `hltb_main`, `release_year`, `acquired`, `tags`.

- **Games.** Records reuse `titles::longest_streak_run` (new; `longest_streak` now calls it) so the 30-minute rule is one
  implementation; the streak card is hidden while goals are off (log item 8) and below 2 days. Latest night is the latest
  *end* of a sitting that started at 12:00 or later (02:47 beats 23:50). First finish (markup, not README) is included and
  uses `finished_in`, so setup finishes never appear. Comebacks reuse `titles::comebacks` and only show a return inside
  the year. The treemap layout is computed in Rust (`layout`: split the sorted weights into two near-equal halves, cut the
  longer side) and returned as 0-1 rects, so TS only maps them to CSS; `aspect` is the box ratio it was cut for.
  Every-game-start-to-end colours by library status (§5.2 map) and starts at the first recorded day.
  **You vs HowLongToBeat** replaces "Guessed and real" and "You and other players" (Gate 1): finished-in-the-year games with
  an HLTB main time, hours are the game's lifetime hours (it is the whole playthrough), `±15%` flag, label "12.4h · +8%".
- **Collection.** `acquired::acquisitions` turns store snapshots into a verdict per copy: a store's first sync is its
  baseline (`AlreadyHad`), a copy first seen in a later snapshot is `Added(day)`; a store first synced later gets its own
  baseline, so connecting GOG in September does not "add" the whole GOG library. A game owned at any baseline is
  `AlreadyHad`; hand-registered games no sync saw are `Unknown`. Months run from the first added or recorded day and
  drop empty months. Release years come from Steam's `release_dates.json`; text that is not a plain date ("Q1 2027") is
  unknown and sits in a "—" column (also counted with the older games in the flow, and said so in the note). New faces and
  old friends follows the markup's three groups: old friends have hours Moth never saw this year (`lifetime - year > 0.05`;
  pre-Moth hours are undated, so a Steam-reported lifetime makes most games old friends and the caption says so), the
  rest are new when added this year, else "from the backlog". Short/medium/long uses HLTB main and leaves endless games out.
  The markup's "How you got them" (Bought/Free/Bundles/Gifts) is gone with money.
- **Platforms.** Store cards group dated sessions by the copy's store; hand-logged sessions (`kind == manual`) are their own
  "Logged by hand" card (the markup's `Manual`), placed store hours belong to their store. Colours are the markup's `SC` map
  (§10 log item 3); Epic (`#8fb3ff`) and Local/Other (`#857f9d`) are not in it. Devices count recorded sessions only: §10.7
  adds pre-Moth hours to a store's usual device, but Year counts dated play only (Gate 1), so the caption says they are left
  out. The library-by-store chart counts a game under every store it is owned on; its totals count each game once.
- **Taste.** Genre weights give each genre an equal share of a game's hours (`stats::genre_mix` credits a game's full hours to
  every genre, so it is not reused; the markup says half). The backlog reuses `planner::wishlist_taste_match_pct` over
  those weights, so "match" is the share of your hours that went to the game's genres, not the prototype's `62 + 120x`
  rescale (which floors every card at 62%). Tags are the hours-weighted most common derived and hand-made tags of games
  played this year.

## Appid namespace and store facts (`moth-core/src/stores.rs`, Phase 12)

`stores::Store` (`Steam`, `Gog`, `Epic`, `Itch`, `Xbox`, `Other`, `Local`; declaration order is the
copy ranking, Local last) is the only code that knows the prefixes: `Store::of(appid)`, `id()`
(`steam`, `gog`, ... for sessions' `source`), `name()` (the printed name: Steam, GOG, Epic,
itch.io, Xbox, Local, Other), `prefix()`, `appid(external_id)`, plus `store_of(appid)` (name),
`external_id(appid)`, `is_steam_appid` (non-empty bare digits). `Store::facts()` answers what a
store can do, so callers ask a fact instead of naming a store:

| Fact | Steam | GOG | Epic | itch | Xbox | Local/Other |
|---|---|---|---|---|---|---|
| `reports_lifetime_playtime` | yes | yes (unverified) | yes (unverified) | no | yes (unverified until a real account) | no |
| `has_launch_url` | yes | yes | yes | no | no | no |
| `cover_source` | Steam CDN | GOG product art | account sync (Epic) | none | none | none |
| Year Platforms `color` | #c3aeff | #e7a6d8 | #8fb3ff | #6fc9bd (teal, not amber) | #857f9d (markup `SC`) | #857f9d |

Every earlier prefix check (`copies`, `covers`, `planner`, `launch`, `tonight`, `watch`, `library`,
`backup`, `commands`, `fetch`, `settings`) calls it. `covers::is_cacheable_appid` is "has a cover
cache and a sane-length id". `recon::is_checked(appid, store_minutes)` and `recon::ignore_key`
make the store-hours check cover every store whose facts say it reports lifetime playtime and has
`store_minutes > 0`; the card alert, the ignore key (`{appid}:{store}`) and the fix actions already
took the store as an argument. itch/Xbox games use the cover placeholder and the Play timer.
`store_default_device("Xbox")` is still the console, also for the OpenXBL connector's games: OpenXBL
does not say whether a title was played on console or PC, so Moth does not guess.

### "Same game as…" (`moth-core/src/same_game.rs`, `src/library_identity.rs`)

Copies group by recorded identity, else by name (`copies::group_copies`). The card's Details tab
offers **Same game as…** (dialog: name search, at most 8 results from
`get_add_copy_candidates(appid, query)`; an empty query lists none) and, on a game with several
copies, **Not the same game** per copy. Both write the `game_identity` table the duplicate merge
already uses, through `same_game::link_rows` / `unlink_rows`:

- link: every copy of both games gets `copy -> other game's first copy`.
- unlink: the copy gets `copy -> copy` (its own game, so name matching no longer pulls it back) and
  the remaining copies point at their first one, so unlinking the canonical copy keeps the rest together.
- undo (`UndoEntry::GameIdentity`) puts each touched row back to what it was (no row means delete).

A launcher sync (`repo::sync_discovered_games`) still skips a merged-away alias but no longer skips
a copy that has a game row of its own, so linking `gog:1` to a Steam game keeps its own launcher link.

## Merging duplicate games (`merge.rs`, `merge_games_tool`)

The pre-Phase-4 watcher recorded two sessions for one process, and a launcher
entry (Lutris slug `x--1`, "Sleepy Launcher") registered a second game next to
the real one. `moth_core::merge::plan_union` is the pure rule: sessions of one
game and one `kind` whose spans overlap collapse into the row with the earliest
start, stretched to the group's latest end, minutes recomputed from the span.
Touching sessions (end == next start) and open sessions are left alone.

`merge::merge_all` runs in one transaction: for each alias it re-keys every
table with an `appid` column (found from `sqlite_master`, so new tables are
covered; `UPDATE OR IGNORE` then delete, so the canonical row wins a key
conflict), re-keys `events.game_id`, drops the alias's `local_games` row, then
applies the union plan to the canonical game. When both games have a row in a table with a combine rule, the
earliest/latest rules ignore an empty date on either side (a `CASE`, not SQLite's multi-argument `min`/`max`,
which return NULL if any argument is NULL). With `--merge-overlaps` (default)
the plan runs over every game; overlaps between different games are only
counted. An alias's `exe_paths` row moves to the canonical game when it has none;
otherwise it is dropped, which is what stops the double recording (the launcher
script and the game exe both matched the same process). `sessions.start` is
globally unique, so a session move can never collide.

Aliases come back from `watch::sync_launchers` (Lutris/Heroic discovery on
every watcher start), not from `local_games.json`: no Rust code reads that
file, it was imported into SQLite once. So the merge records
`alias -> canonical` in `game_identity` and `repo::sync_discovered_games` skips
any appid found there (keeping only the launcher reference for the canonical
game if it has none). (The JSONL event logs this once referred to were removed in A59.)

`merge_games_tool --db <path> --alias A --canonical C [...] [--apply]`: dry run
by default (throwaway copy via `VACUUM INTO`); `--apply` first writes
`<db>.pre-merge-<timestamp>` via `VACUUM INTO` and aborts if that fails.

### Year view empty lines and the collection flow axis (post-Phase 8 cleanup)

- `YearView.empty` (`moth-core/src/year_view/empty.rs`) holds one line per tab that has `TabBody` (Games, Collection,
  Platforms, Taste). The frontend renders it when every section of that tab is `None`; the copy lives in Rust so every
  platform says the same honest thing and no TypeScript constant has to guess why a tab is empty.
- `CollectionFlow.months` runs from the first to the last month with an add or a finish and keeps the quiet months between
  them as zero columns, so the time axis does not jump (Jun to Aug).
- `Loaded` in `placement.rs` stays one struct: its two method groups (pending deltas, context for the maths) both read
  `recorded`, and splitting would clone the session list on every load.
- A view that has a `World` builds `Loaded` from `world.sessions` (`Loaded::load_rows`, `placement::delta_entries_in`,
  `pending_and_left_out_in`) instead of reading the session table a second time: Year's untracked play, Nights and Rewind
  through `year::input`, and Settings' review counts (performance pass nine; at 20 000 sessions each second read cost
  about 25 ms). `World::load` and these reads see the same rows, so the answers do not change.

## Cached World (0.1.3, `library.rs`)

`World::load` costs about 50 ms on real data and every screen, card and Day sheet used to run it. Commands now call
`World::shared`, which keeps the last `Arc<World>` in `WORLD_CACHE` and answers it again while its key holds:

- the database file (path, and on Unix its device and inode, so a file put in its place is not mistaken for it) and the data folder;
- `PRAGMA data_version` read on a read-only connection the cache keeps open on that file. SQLite changes the number
  whenever any other connection, in this process or another, has committed since the last read, and only once the
  commit is visible. A generation counter bumped from `db::write` or a commit hook was not used: many writes run
  outside `db::write` (plain `execute` in autocommit), and SQLite runs the commit hook before the commit lands, so a
  read in between would key old rows under the new number;
- every file in the data folder except `moth.sqlite3*`, by name, change time and size (release dates, genres, tags,
  achievements, DLC, Game Pass, HowLongToBeat status and any file a later `World::load` reads). While a file changed in
  the last 2 s (`SETTLED`, as in `json_io`) nothing is kept, since a second change in the same time tick would look the same;
- the local minute, so `now`, today and a live session's elapsed time are never more than a minute old.

The key is read before the load, so a change during a load makes the next call load again. Inside a write
(`!is_autocommit()`), on `:memory:` and when the watch connection cannot be read, `shared` loads fresh and keeps
nothing. Only one World is kept (one database per app); delete-all calls `forget_shared` to close the watch connection
before the files go. `World::load` stays for tests that change a World in place.

## Rewind (Phase 9 backend, rebuilt for v21 Rewind v4 in Phase 13b; `moth-core/src/rewind_view.rs`, `src/rewind.rs`)

`get_rewind_view(scope)` maps Year's own numbers to up to 17 chapters (`RewindView`), skipping chapters with nothing true
to say. The pure side builds a `YearView` over a *scoped* `YearInput` and reads raw facts through Year's `Ctx`, so nothing
is recounted differently from Year. Rationale:

- **Month scope = the same input cut to that month** (`scope::month_input`): sessions of that month, `today` = the month's
  last day, finishes and "added" dates outside the month dropped, lifetime hours stopped at month end (so "started" keeps its
  Year meaning). Year's own month window only scopes the card and Platforms; the Rewind needs every chapter scoped. Cost: no
  comebacks in a month (they need a 30-day gap), month-end Up next is today's.
- **The 17 chapters** (ids are positions; the segment label reads "Name", the counter "NN of total" and the total shrinks when
  chapters skip). Opening, Share and End always play and are not content; `playable` = at least 3 content chapters (Gate 2).

  | id | chapter | skipped when |
  |---|---|---|
  | 1 | Your year (hours, games, nights, finished, platforms; "@handle · your 2026", no handle part without a handle) | never |
  | 2 | Your number one | no games |
  | 3 | Top three | under two games |
  | 4 | Month by month (each month's own most-played cover, best month lit) | month scope, or under two months |
  | 5 | Biggest night (date, duration, main cover, sessions in order) | under two play days, or under 1h |
  | 6 | Moments | under three moments |
  | 7 | Your rhythm (hour bars, week circles, longest run) | under three sessions |
  | 8 | Where you played (devices, plus a store strip) | under two devices; the strip alone hides under two stores |
  | 9 | Your shelf | no game added after a store's first sync and no long-owned finish |
  | 10 | Finished | no finish after setup |
  | 11 | Achievements | no gains and no 100% game |
  | 12 | Year on year | month scope, no last-year play, or no hours the same days last year |
  | 13 | All time | month scope, or no pre-Moth hours and only one year of play |
  | 14 | Titles (one lit, up to five listed) | no titles |
  | 15 | What's coming up | empty Up next, once finished games are removed |
  | 16 | Share | never |
  | 17 | The end ("That was your year", "Light in the dark.") | never |

- **Dropped as chapters:** Lights (heat calendar: its nights count moved to chapter 1 and its longest-run line into chapter 7),
  How they ended (replaced by Shelf and Finished; the set-aside note is one optional line on Finished), Taste (the top genre
  stays as the share card's footer, gated by the Settings "genres" switch) and Your type (kept as a share-card lead and footer,
  gated by `share_type`). The confetti is gone with them: no `Burst`, no `burst` field.
- **Chapter 8 invariant:** the devices' hours, the store strip's hours and the window's hours are the same number (a unit test
  holds it). The strip buckets the window's sessions by the store played (hand-logged play is its own bucket), `owned_games`
  counts the library by store. Hours from before Moth have no device or day, so they are not in this window; they appear once in
  chapter 13.
- **Chapter 9 (shelf):** two columns, "Added in 2026" (`Acquired::Added` inside the span) against "Already owned"
  (`AlreadyHad`; `Unknown` is left out), by still going (played in the span), finished (a finish in the span after setup) and
  not started (no session and no lifetime hours). A game sits in at most one cell. The lit cell is the finishes from already-owned
  games, each labelled with the game's **release year** ("released 2019"). Purchase dates are not stored, so Rewind never says
  when something was bought, and no title depends on one. The "bought now / had before" answers are already applied in
  `year_view::acquired`.
- **Chapter 13 (all time):** "Before Moth" is derived (lifetime hours minus what Moth recorded, `Ctx::pre_moth_hours`) and shown as
  **one block**: stores give totals, never per year. The years since joining are Moth's own sessions per calendar year (starting
  at the join year, or earlier if a session predates it), so before + years = total. `joined` comes from the profile's
  tracking-since day, else the first store sync's day (`rewind::joined_on`); library at join and added since are the
  acquisition counts.
- **Chapter 12:** leads with "+3 more finished than 2025", else the hours; a drop uses neutral copy ("A quieter year than 2025"),
  a `negative` flag and a cream bar, never red.
- **Display copy built in Rust (step 6a).** The frontend renders these as given and never derives them: chapter 12 rows carry a
  signed `delta_label` ("+14h", "−23m", "+3"; absent when level; counts read "+3", not "+3 games") and the body a `sub_line`
  ("9 games to the credits this year, 6 last year", omitted when neither year finished anything). Chapter 13 adds `joined_label`
  ("since you joined Moth on 28 Sep 2024", only with a join date), `with_moth_label`/`with_moth_hours` (total minus the before
  block, so before + with = total; only when there is a before block) and `provenance_note` ("From Steam and GOG, counted before
  Moth", naming only stores that hold pre-Moth hours, from each game's `stores`, never Local/Other). `TitleBadge.category`
  comes from the title key (Finishing, Streak, Ritual, Patience, Loyalty, Return, Curiosity) and chapter 14 has `count_label`
  ("1 of 6": the lead always shows first). Chapter 6 has `count_label` ("8 moments"), chapter 17 `farewell` ("See you in 2027.",
  today's year plus one). Month scope has no chapters 12 and 13, so none of this reaches it.
- **Chapter 15 `tonight_estimate` is not built:** Tonight's Up next carries no "Tonight would suggest this" fact (the picks and plan are
  separate views from the queue), so a line there would be invented. The chapter shows the queue's own `~Nh left` and `~date`.
- **Chapter 16:** leads are hours, top game, a title, finishes, type or days; "Show covers" is a Settings-only switch
  (`covers_allowed`), "Show my name" is client state.
- **Chapter 11** is the newest snapshot at or before the period's end minus the last snapshot before its start (else the
  first inside it), per game played in the period. Snapshots exist only on sync days, so it undercounts; a single snapshot
  gains nothing. No rarity until Phase 12.
- **Chapter 6 (Moments)** keeps the 8 most important of: first session, first/other finishes, a comeback, longest sitting, biggest
  night, the last three hour milestones, and the streak behind the Streak keeper title. Titles other than the streak have
  no date, so they aren't on the timeline.
- **Year integration**: `year_view::build` leaves `card.rewind` locked and each month cell's `rewind` (`RewindScopeRef { year, month, label }`) `None`; `year::build_view`
  calls `rewind::annotate_year` (the Rewind builds a Year view, so Year can't call it). It only marks which months have a Rewind; it never builds or saves one, because the Year view reads on a `query_only` connection (the save would always fail). Months are saved when a Rewind is opened or listed on a read-write connection. The Year card path uses the queue
  without timing copy; the full Up next comes from Tonight only for `get_rewind_view`.
- **Month-end nudge**: `get_rewind_nudges` is computed from the clock on every call: the month before today, if it has a
  playable Rewind and `rewind:YYYY-MM` isn't in `inbox_dismissed`. The frontend reads it on app start; the watcher tick emits
  `day-changed` on the first poll after the local date changes (never on its first poll), so a running app re-reads it
  after midnight. `dismiss_rewind_nudge(key)` writes `inbox_dismissed`.
- **Copy.** `RewindView.copy` (`rewind_view/copy.rs`) holds the fixed words around the chapters (opening unit, scroll cue, hour axis, controls, share builder labels, buttons, toasts); the counter is `"3 of 17"` like the markup. Chapter 8 rows are `DeviceBar`s (name, logo key, share, bar, hours, top game) as the markup draws them.
- The support nudge shows only while `support::link()` has an address.
- `rewind_view_smoke_test` is the real-data check (the legacy `rewind_smoke_test` was removed in Phase 11a).

## Settings, profile, support, onboarding, public page (Phase 10 views)

Pure builders in `moth-core` (`settings_view/`, `profile.rs`, `support.rs`, `public_page.rs`, `onboarding.rs`, `permission.rs`);
impure loaders and commands in `src/{settings,profile,support,public_page,onboarding,notify_permission}.rs`.

- **One write path for Settings.** `set_setting(key, value)` takes a row's `key` and one of its options' `value` ("on"/"off" for
  switches) and answers `SettingsChange { view, toast, undo }`. Switches and `idle_minutes`/`screen`/`text_scale` go through the
  existing `repo` toggles/values (validated there); `weekly_goal` and `week_start` are prefs (the maths reads them) and undo
  through `UndoEntry::Prefs`; the rest undo through `UndoEntry::Setting`. `notif_permission` lives in `settings_values` but is
  not writable from the screen. The older `set_settings_toggle`/`set_settings_value` were removed in Phase 11a.
  The toast is built from the view after the change (`settings_view::change_toast`), so its words match the row's labels.
- **Stores.** All 16 rows in v20 order (HoYoverse was removed on 2026-11-06: it is not a store, and its local games stay in the Library), connected first. Real connectors: Steam (key in the secret store), GOG and Epic
  (auth files); Heroic/Lutris discoveries land under GOG/Epic and hand-registered `local:` games have no row. The other rows
  read "Log by hand" with no actions (README section 12). Game counts come from the Library cards by appid namespace; the
  sync time is the newest snapshot day of the linked Steam account (GOG and Epic share that snapshot bucket); "N games differ"
  counts pending store-hours questions (`placement::Loaded::pending`). Steam's connect flow is `ConnectFlow::SteamKeys`; the
  other agent's `get_steam_setup` replaces the config-file check when the screen is wired.
- **Inert, on purpose.** "Share anonymous usage" still stores its switch but says Moth sends nothing yet; the phone device row
  reads "Arrives with sync"; the Profile section has no sync buttons.
- **Shell reads.** `get_shell_prefs` returns `DisplayPrefs` (reduce motion, screen, text scale, high contrast, covers, lit by
  play) and `onboarding_done`, so the shell can style itself and decide on onboarding before it draws.
- **Local profile (A45 C1).** There are no accounts: no sign-in, sign-out, create or reset commands, no Auth dialog and no plan.
  `profile.rs` keeps the local identity: `profiles.display_name` (the only name), the avatar, and the handle; all three sync between paired devices (see "Synced profile"). The handle lives in
  the `account` table (`uuid`, `handle`); `save_handle` upserts those two columns and `load_handle` reads one. The legacy
  columns (`name`, `email`, `signed_in`, `plan`, `sync_on`, `last_sync`) are dropped on open after a backup (A45 C1b; see
  "v20 migration", item 7; tests in `schema_v20.rs` and `an_existing_handle_survives_the_account_column_drop`). `repo::current_user`
  stays: it is the local profile id the sync code keys on. Name and handle edits undo through `UndoEntry::Identity`
  (`IdentitySnapshot { uuid, display_name, handle }`). Settings has a Profile section (name, handle, picture) in place of Account;
  the avatar menu is `ProfileMenu` (frontend `AvatarMenu`, `ProfileProvider`, `useProfile`). First run lost its "Sign in" link and its placeholder providers (Discord, Google, email,
  Apple): the Steam step offers Steam or Not now, and the Name step follows once Steam is started (no route or `account` value is stored). Delete all data wipes the device only; store accounts are untouched.
- **Support (A45 C2).** One constant, `moth_core::support::SUPPORT_URL`, empty until the seller account is approved. `support::link()`
  accepts only a plain `https://` address with no whitespace or control characters; while it is `None` the avatar menu, the
  Settings data links and the Rewind share nudge leave the Support entry out (the Rust builders decide, the frontend draws what
  it gets). `open_support_link` takes no argument and opens that address with the opener, or says there is none. The plans,
  prices, links list, `support.json`, `get_support_view`, `support_choose_plan`, `repo::account_plan` and the Rewind supporter flag
  are gone. The `account.plan` column is legacy and unread (see Local profile).
- **Public page.** Built from Year's facts with the share switches (hours, top games, type); setup finishes are excluded by
  Year's own rule. No Copy link and no URL bar. Decision: the address (`moth.gg/handle`) appears as plain text only once a handle is
  saved, labelled "Where your page will live once sync arrives". The private banner follows `public_rewind_link`; Make it
  public is `set_setting("public_rewind_link", "on")`.
- **Onboarding.** The four-step view and its commands (`get_onboarding_view`, `onboarding_done`) were removed in Phase 13c step 6; first run (below) replaced them. `replay_setup` flips `prefs.onboarding_done`.
- **Notification permission.** Moth asks in context (`get_permission_view` with `release`, `night` or `settings`) and records
  the answer in `settings_values.notif_permission`; the real call is the notification plugin's Rust `request_permission`. The
  plugin always reports granted on desktop, so a system "denied" (mobile) wins and otherwise Moth's own record decides. The
  Settings banner shows only while denied. "Not now" needs no call and records nothing.

## Star Moth on GitHub (2026-12-16, `src/github_star.rs`, `moth-core/src/star_nudge.rs`)

- **Device flow, no secret.** `star_start(openBrowser)` posts `client_id` (`moth_core::star_nudge::GITHUB_CLIENT_ID`, a GitHub App whose
  only permission is Starring) to `github.com/login/device/code` and answers `StarFlow::Waiting { user_code, verification_uri, expires_in }`
  with GitHub's own `expires_in`. A `Tasks` job (`github_star`) polls `login/oauth/access_token` at GitHub's `interval` (+5 s on `slow_down`) until
  `expired_token`, `access_denied`, a token, or the code's lifetime passes; a token goes straight into one
  `PUT api.github.com/user/starred/GetMoth/Moth` (204 = `Done`) and is dropped. It is never stored, never logged, and `StarFlow`
  has no field for it (`diag.rs` leak test runs the flow). No answer, an unreadable answer or a refused PUT read as `Offline`.
  https only, 30 s timeout, 16 KB answers, no redirects.
- **One flow at a time.** `star_status` reads it, `star_cancel` and a new `star_start` replace it; a replaced run's job stops at its next poll
  and never writes its outcome. Delete all, a restore and the exit cancel the job (it naps in 200 ms steps and is waited for): the flow goes
  back to `Idle` and nothing is written, so a late approval cannot put `star_nudge` into a wiped database.
- **The nudge.** `get_star_nudge` answers `StarNudge { show, available }`. `available` is false while the Client ID is empty: the
  Plan line and the About row stay hidden and `star_start` refuses. `show` comes from `star_nudge::show_nudge`, the one place the
  trigger lives: it shows while the person is using the app (not during first run, not while a session is recording) until they
  star or press "Not now", which hides it for 7 days; after that it shows again, and every "Not now" snoozes another 7 days.
- **State.** `settings_values.star_nudge` = `not_shown`, `starred` or `snoozed:YYYY-MM-DD` (the first local day it shows again; an
  unreadable value reads as `not_shown`), device-only like every other value (so not in backups, cleared by Delete all).
  `dismiss_star_nudge` writes `snoozed:<today + 7 days>`, Done writes `starred` through the writer; neither
  overwrites `starred`. Not writable through `set_setting`.

## Imported hours, import/export, delete, Steam setup (Phase 10 data)

**Imported hours** (`imported_hours.rs`, table `imported_hours`): one undated number per game from a
spreadsheet. `moth_core::data_io::played_hours` is the only place totals combine: a connected
store's lifetime hours win when it reports the game (`store_minutes > 0`) and phone play is added on top; otherwise Moth's own
sessions plus the imported hours. Store and imported hours are never added. `views::merged_owned`
carries the number, so `compute_games` (Library, card, Tonight) and the stats ranking use it; Year
and Rewind read dated sessions only and are unchanged. Re-importing replaces the number.

**Lutris hours (0.1.3, `launchers::read_lutris_playtime`, `imported_hours::record_local`).** Each launcher rescan
(`watch::chores::sync_launchers`, Lutris switched on) reads `games.playtime` (hours, REAL) of installed games from every
Lutris `pga.db`, read-only and with no journal, keyed like the game list (`resolve_appid`); the larger value wins
across places. A missing file or a `games` table without `playtime` gives nothing (one debug log line); a NULL, zero,
text or out-of-range value is skipped. A game gets an `imported_hours` row with source `lutris` only when it is in the
library (`local_games` or `owned_games`), has no store total, has no imported number yet, and Lutris counted more than
Moth's own sessions of it. The row holds Lutris's minutes less those sessions, so play Moth recorded (also through
`lutris:rungame`) is not counted twice. Like the phone's baseline it is written once and never raised; later play
counts through Moth's sessions. From Lutris only `pga.db` is opened; no Lutris auth or service token file
is opened. GOG Galaxy's `GameTimes` is already read as the GOG/Epic local library's store total ("GOG Galaxy as a local
library") and needs no baseline.

**Heroic and emulator hours (0.1.3, `launchers::read_heroic_playtime`, `emulators::played_before`, `imported_hours::record_local`).**
The same once-written rule as Lutris (`record_local` checks read-only first and again inside `db::write`, so nothing
is written twice and no empty write runs), with source `heroic` or `emulator`.
- Heroic: each launcher rescan with Heroic on reads `store/timestamp.json` (`totalPlayed`, minutes per app name) of
  every Heroic place and keys it through the games Heroic installed (`InstalledVia::Heroic { app_name }`); the larger
  value wins across places. GOG and Epic games already carry this number as their store total while no sign-in
  exists ("Heroic as a fallback library"), so the baseline lands on Amazon and sideloaded games and on store games
  whose store total is zero.
- RetroArch (`runtime_file.c`): `playlists/logs/<content>.lrtl` (aggregate) and `playlists/logs/<core>/<content>.lrtl`
  (per core), JSON with `"runtime": "H:MM:SS"`; `<content>` is the file name with its last extension cut. Per-core logs
  add up; the aggregate and that sum give the larger. Read from `$XDG_CONFIG_HOME/retroarch`, `~/.config/retroarch`,
  the Flatpak's config and on Windows `%APPDATA%\RetroArch` and beside the program. A custom `runtime_log_directory`
  is not followed. Only logs named like an emulated game's file are opened.
- Dolphin (`Core/TimePlayed.cpp`): `TimePlayed.ini` in its config folder, `[TimePlayed]` `<game ID> = <ms>`. The game
  ID comes from the first 0x78 bytes of the image (`bounded::read_head`): a plain `.iso`/`.gcm` header, or the copy WIA
  and RVZ keep at 0x58, with the GameCube or Wii magic. `.gcz`, `.ciso`, `.wbfs` and `.wad` give no ID and no hours.
  Images are opened only when Dolphin listed any time and only for GameCube/Wii games with no number yet.
- PCSX2 (`GameList.cpp`): `inis/playtime.dat` in its data folder (`$XDG_CONFIG_HOME/PCSX2`, `~/.config/PCSX2`, the
  Flatpak's `~/.var/app/net.pcsx2.PCSX2/config/PCSX2`, on Windows `Documents\PCSX2` and beside the program). Fixed-width
  lines: a 32-character serial, the total in seconds (20), the last play (20); a line of another length is skipped
  and a serial's first line wins, as in PCSX2. The serial comes from the disc, not from PCSX2's binary
  `cache/gamelist.cache` (its layout changes with `GAME_LIST_CACHE_VERSION`): Moth reads a plain `.iso`'s primary
  volume descriptor (sector 16), its ISO 9660 root folder (at most 64 KB) and `SYSTEM.CNF` (at most 4 KB) through
  `bounded::read_at`, and turns the last `BOOT2`/`BOOT` line into the serial the way `CDVD.cpp`
  `ExecutablePathToSerial` does (`cdrom0:\SLUS_209.46;1` is `SLUS-20946`). `.chd`, `.cso` and `.m3u` give no serial and
  no hours. Images are opened only when `playtime.dat` lists any time, and only for PS2 games with no number yet.
- PPSSPP (`Core/Config.cpp`, `PlayTimeTracker::Load`): `PSP/SYSTEM/ppsspp.ini`, section `[PlayTime]`, `<DISC_ID> =
  <seconds>,<last played>`; a value without both numbers is skipped. The folder is `$XDG_CONFIG_HOME/ppsspp`,
  `~/.config/ppsspp`, the Flatpak's `~/.var/app/org.ppsspp.PPSSPP/config/ppsspp`, on Windows `memstick` beside the
  program and `Documents\PPSSPP` (all places unverified; a wrong one gives no baseline). The ID is `DISC_ID` in
  `PSP_GAME/PARAM.SFO` of a plain `.iso`: `bounded::read_at` reads the root folder (at most 64 KB), the `PSP_GAME`
  folder and the SFO (at most 64 KB), and `emulation::sfo_text` reads the PSF layout (`\0PSF`, key and data table
  offsets, entry count, 16-byte entries; text formats only; at most 256 entries, every offset bounds-checked).
  `.cso`, `.pbp` and `.chd` give no ID and no hours.
- RPCS3: `GuiConfigs/persistent_settings.dat` (`persistent_settings.cpp`, a Qt INI) in its config folder
  (`fs::get_config_dir()` + `/GuiConfigs/` in `settings.cpp`), section `[Playtime]`, `<serial> = <milliseconds>`
  (`gui_application.cpp` adds `QElapsedTimer::restart()` per 10 seconds and on stop). Read from
  `$XDG_CONFIG_HOME/rpcs3`, `~/.config/rpcs3` and the Flatpak's `~/.var/app/net.rpcs3.RPCS3/config/rpcs3` (the Linux
  places are unverified); Windows is not read, since RPCS3 is portable and has no default place. The serial is
  `TITLE_ID` in `PS3_GAME/PARAM.SFO` of a plain `.iso`, read like PPSSPP's. Most PS3 dumps are folders, which
  Moth's file-based scan does not list, so `System::Ps3` lists `.iso` only and covers little. Launch is
  `--no-gui <file>` (`arg_no_gui` and `parser.positionalArguments()` in `rpcs3.cpp`); that RPCS3 boots an `.iso` from
  that argument was not checked.
- RetroArch, Dolphin, PCSX2, PPSSPP and RPCS3 minutes add up (different programs, different play; RetroArch's PPSSPP
  core does not write PPSSPP's ini). A log name, game ID or serial two games share counts for neither. Emulator hours are read after each emulated-folder scan
  (`emulators::changed`), not by the watcher.
- Not read: Ryujinx/Ryubing (`games/<title id>/gui/metadata.json`, `timespan_played`) is for Switch, which Moth has no
  emulated system for, so nothing in the library could carry its hours. None of these formats was measured on a real
  install; RetroArch, Dolphin, PCSX2, PPSSPP and RPCS3 are checked against their source only (PCSX2's, PPSSPP's and
  RPCS3's data-folder locations are from memory, not their source).
- Playnite's own library (`library/games.db`) is a LiteDB file opened `Mode=Exclusive` while Playnite runs; reading
  it would need a LiteDB reader (a new dependency). Playnite's JSON export is imported instead (`playnite.rs`), and
  Bottles and Faugus Launcher already have their own imports (`moth_core::library_import`, `launcher_imports.rs`).

**Import** (`data_io.rs`, `backup.rs`): Rust opens the dialog and reads the file (64 MB cap, the same limit an export is held to, so every export can be read back; UTF-8,
UTF-16 with BOM, else Windows-1252). CSV dialects: comma, semicolon or tab (guessed from the header),
quotes, `""`, embedded newlines, BOM, CRLF. Columns are matched case-insensitively by alias
(Name/Title/Game; Hours/Playtime/Time played...; Status/List...). The aliases are from memory of the
Backloggd and HowLongToBeat exports, not checked against a live export. A name seen twice in a file
counts once, keeping the larger hours. The legacy `import_csv` wrapper (removed in Phase 11a) went through the same
path; `import_file` is the one entry point. A Moth backup merges: a session is identified by (start, appid); the same game at the same
start is a duplicate and left alone, the same start on another game is a different session and is added; prefs are added
where missing, scalars only while yours is still the default; store-hour decisions are exported but
not replayed. Every key in `moth_core::device_settings` (the device-only toggles and values, `notif_permission` among them) is neither exported nor restored; this replaces the earlier two-key list, and an old backup that still holds such keys restores with them ignored. A backup
restore is one undo (`UndoEntry::Many`). Every other import is one `UndoEntry::ImportedGames`: per game it keeps
whether the import created it, the pre-Moth hours it wrote and the ones they replaced, and the preference rows the
file's status changed (`prefs_rows::changes` split by appid). The report lists each game under Added or Matched
(`ImportSummary.games`) and each game with something to take back gets the token `{import token}:{appid}`:
`UndoStore::take` lifts that one game out of the import's entry, so the whole-import Undo afterwards takes back
only the games left, and a game's token finds nothing once the whole import was undone. `data_io::undo_games` runs
in one `db::write`: preference rows through `set_events::revert_pref_rows` (a row changed again since is left
alone), hours through `imported_hours::restore`, the added games through `remove_local_games`, so every synced row
goes through the event log as before.

**Picked files.** The dialog's answer may be an Android `content://` URI, which `into_path()` refuses, so `tauri-plugin-fs` is
registered in Rust only (no capability: the page gets no file access) and `data_io::read_picked_text` / `write_picked` open
the pick through `app.fs().open`. The reader is `read_text_capped_from` (any `Read`, capped at 64 MB + 1 byte, no
`is_file` check since a provider's descriptor is not a plain file). On the phone the file opens write-only and is truncated; if the provider refuses truncation it is reopened and cut with `set_len`, and a write is refused when an old longer tail would be left. On a PC the bytes go to a temp file in the same folder and are renamed over the target, so a failed write leaves the old file. Messages use `picked_label`: the full path on a PC, the file's name on the phone.
Other pickers (cover, report, folder choices) still use `into_path`.

**Backups** never read `config.json` or the store login files. The SteamID is kept (public); the Web
API key, the GOG/Epic tokens and the itch.io/OpenXBL keys never are.

**Delete all data** (`delete_all.rs`): Rust re-checks the phrase `DELETE` and the roots, stops and joins every
background writer first (nothing is changed if one cannot be stopped in time), then writes
`<install>/files/moth-backup-<stamp>/{moth-backup.json,moth.sqlite3}` (a sibling of the data folder,
so it survives the wipe), verifies both, then removes every entry inside the data
folder plus `files/config.json`. Roots are validated lexically (absolute, no `..`, not near the
filesystem root, backup outside the data folder); symlinks are removed, never followed. The caller
then calls `restart_app`; the next open creates an empty database, which starts onboarding.

**Steam setup** (`steam_setup.rs`): format check, one `GetPlayerSummaries` call, then the key goes into the
secret store as `steam_api_key` (P6/A32; the SteamID is the profile's linked Steam account, no longer in `config.json`). Network errors are fixed sentences
because reqwest's own text contains the key. The key is never returned, only `•••• 1234`. Success
also links the SteamID to the profile (`linked_accounts`), which nothing else wrote.

### Phase 10 security-review fixes

- **A bad backup or row cannot crash a launch.** `plan_sessions` requires `start` (and `end`, when present) to be RFC 3339 and minutes to be finite, `0..=MAX_HOURS * 60`; `backup::sanitise_prefs` drops date-valued prefs (`completed`, `set_aside`, `dropped`, `plan_due`, `plan_reminders` keys) that are not `%Y-%m-%d`, clamps `hours_per_week` to `GOAL_MIN..=GOAL_MAX`, and drops out-of-range manual lengths, hour fixes and imported hours. Everything dropped is listed under the summary's `skipped`/`conflicts`. As defence in depth, `repo::load_sessions`/`sessions_of_games` skip a row whose start is unreadable and blank an unreadable end, `SessionRow::try_domain` replaces the panicking `to_domain`, and the views read stored dates through `dateutil::try_parse_*`. `parse_dt`/`parse_date` still panic by design for internal values.
- **Import/restore is all-or-nothing.** `import_text` and the file import run in one `db::write_msg`; `save_prefs` and `insert_sessions` call `db::write` too, so they join it as a nested savepoint (or start their own transaction when called alone).
- **Delete.** `paths::normalise_app_dirs` resolves the install root once at startup (the dev root is `src-tauri/..`), because Delete refuses any path containing `..`. Only the root is canonicalised, not the data folder, so a symlinked `files/data` stays visible: Delete refuses a data folder that is itself a symlink, or that has no `moth.sqlite3`. A link further up the path is fine (`/home -> /var/home` on Fedora Atomic; Windows `canonicalize` returns a `\\?\` form that never equals the stored path, so comparing canonical forms refused every wipe). Entries inside the folder are removed as links, never followed. It removes only an allow-list of what Moth makes (database + WAL/shm, known JSON caches, store logins, `art/`, `events/`, `logs/`, `.bak`/`pre-*`/`removed-features-export-*`) and reports everything else as `left_alone`. The order is: confirmation phrase and root checks, in `stop_background` set the `Wiping` flag, **stop and join the watcher** (`WatchHandle::stop_and_join`, no sleep) and wait for running connector syncs and the LAN loop, then hold the sync-pass lock for writing (`device_sync::block_passes`), then the safety backup (folder 0700, files 0600), then `db::refuse_opens` for the data file, move the Wine prefixes aside, wipe, and remove the keychain entries. If the backup fails (or the delete gives up before removing anything) the flag is cleared, the watcher is restarted (`WatchHandle::resume`) and a cover fill is started again (`covers::spawn_fill`), because the delete had stopped it. The command is `async` + `spawn_blocking`. From `db::refuse_opens` to the end of `secrets::remove_all` the `wiping::Destructive` guard is held; `RunEvent::ExitRequested` (tray Quit, a newer Moth taking over, SIGTERM, update install) calls `prevent_exit` while it is held (`wiping::hold_exit`, restarts excepted: Tauri ignores prevent for those), and `delete_all_data` takes the held exit once, runs the post-wipe steps (Google revoke, undo store, webview storage) only when the wipe succeeded, then calls `app.exit(0)` if an exit was held and returns the result, so a failed `wipe_keeping` still exits (the person asked to quit). `wiping::enter_destructive` also sets `PARTLY_DELETED`, which is never cleared until restart: a later `delete_all_data` is refused up front with a Busy error before it pauses anything, so a refused retry never resumes the watcher on a wiped folder. The message depends on `WIPE_COMPLETE` (set by `mark_wipe_complete` when the wipe succeeded): "Your data was deleted. Restart Moth first." after a success, "Part of your data is already deleted. Restart Moth, then delete again." after a partial failure. `wiping::start_delete_run` takes the run guard first and only then checks for an earlier wipe, releasing the guard on refusal, so the check cannot race a run still going. A failed safety backup answers with `delete_all::backup_failed` (`IpcError::with_detail`, Internal): the page reads "Nothing was deleted. The safety backup failed...", the raw error is the logged detail. `IpcError::with_detail` strips URL query strings from the logged detail like the `From<String>` path. A wipe that fails after the backup answers with `delete_all::partly_failed`, built directly as an `IpcError` (`IpcError::with_detail`) because the sentence names the backup folder path and `classify` would call that technical; the raw error is the detail. The busy refusal of `start_delete_run` is `ErrorCode::Busy`. The write-before-read order in `wiping::hold_exit_now` (set `EXIT_HELD`, then read `DESTRUCTIVE`) is load-bearing: with the opposite order an exit request landing between the wipe's last read of the flag and `take_held_exit` would be held and never replayed. A second `delete_all_data` while one runs is refused up front (`wiping::start_delete_run`, a guard held for the whole command; `Wiping::active` cannot serve because it stays set after a partial failure). The takeover waits up to 15 s before it kills, so a wipe that runs longer can still be killed. After the wipe the main webview's own storage (WebKit/WebView2 caches, localStorage) is cleared with `clear_all_browsing_data`, which is asynchronous and fire-and-forget: the call errors only if the event loop is gone, and Tauri logs the platform's own failure (an old WebView2 runtime, for one), so Moth does not see it. `tonight_queue_remove` for a game that is not in the queue is a no-op like the move. `restart_app` drops `--hidden` from the arguments so the restarted Moth shows its window, and restarts directly (`cleanup_before_exit` + `tauri::process::restart`), skipping `RunEvent::Exit`: only Delete all may call it. Android restart is unverified. `Wiping` is checked by `sync_library` (between phases), cover fill (before each fetch and before each write), the GOG/Epic token refresh (before the request; the rotated token is still saved while the delete is cancellable, and is dropped only once `wiping::destructive()` says the point of no return has passed), and the GOG/Epic sign-in (`connect_store`, the login window's exchange: checked first and again after the token answer, just before the token file is saved). A cover worker already past its last check can still land one cached image after the wipe; it is only a cache. The window-geometry save (`desktop::save`, at close and exit) and the update-state saves (`get_whats_new`, `defer_update`, `dismiss_whats_new` and the save at the end of an update check, which can finish after a 15 s fetch) also skip while `Wiping` is set. Only the `main` window is remembered, saved or hidden to the tray on close (`window_acts`); the store sign-in windows and popups close for real, so their Destroyed watchers run and the window geometry file is never overwritten by them. `tonight_queue_move` for a game that is not in the shown queue is a no-op: nothing is saved, no Undo is pushed, and the answer has an empty toast and token (the Tonight screen shows no toast then).
- **No secret in an error.** reqwest puts the full URL (with `?key=` or a token code) in its error text, so every request in `fetch/` goes through `fetch::scrub` (`without_url`) before `?`.
- **Settings.** `set_setting` accepts only `settings::WRITABLE_VALUES`, so `notif_permission` stays Rust's. Undo's `before` comes from the stored row or else the table default (`repo::toggle_default`/`value_default`).
- **Hours across copies.** `data_io::group_played_hours` (Year, Library): when any copy of a game has a store total, other copies' imported hours are not added. Import matching (`known_games`) uses only the current store account, like the views.
- **Export.** The CSV formula guard also catches whitespace before `=+-@`, and the Sessions date/time columns go through it. `AccountForm` has a hand-written `Debug` that hides the password.

### Phase 10 UI gap fixes

- **Disconnecting a store** (`disconnect.rs`, replaces `commands::disconnect_store`): Steam, GOG and Epic. Steam deletes the `steam_api_key` secret, strips any legacy `steam_api_key`/`steam_id` from `config.json` (atomic temp file + rename, mode 600, every other key kept, a corrupt file is left alone) and deletes the profile's Steam `linked_accounts` row; GOG/Epic delete their token file. Owned games, snapshots and sessions are never touched. The command refuses while `Wiping` is set (`set_steam_credentials` too) and answers `StoreChange { view, toast }`, no Undo (a key cannot be put back). Consequence to know: the views read the Steam library through the linked SteamID, so the Steam-owned games drop out of Library and Tonight until the same SteamID is connected again (the rows stay in `owned_games`); the toast says so. Tests use temp trees and an in-memory database.
- **Refresh-after-disconnect tests use an in-memory connection.** The stub token server runs `disconnect` inside its request handler, while the refresh client waits under a 30 s timeout. Opening the real `moth.sqlite3` there ran the schema init behind `db::INIT_LOCK`, which every parallel test shares, so a loaded full run could push the handler past the timeout; the client then saw "couldn't reach" (login not yet moved) instead of "disconnected". GOG/Epic disconnect never reads the connection, so `fetch::tests` pass `Connection::open_in_memory()`.
- **Change key** is `StoreActionKind::ChangeKey` on the connected Steam row; the screen opens the same Steam dialog, which reuses `set_steam_credentials` and shows only the masked key.
  Steam connected without a saved key (the PC's Steam files) is a supported mode: the same action reads "Add a key" and the row keeps its connected state.
- **Saving a file on a PC (`replace_file`).** The export is written to a new randomly named `.<name>.<hex>.moth-tmp` beside the target (`create_new`, so a planted name is never followed), flushed, given the old file's permissions, then renamed over it; a symlinked target is resolved first so the link survives; temp files left by an earlier crash are removed first. Export, import file reads and the write run on `spawn_blocking`.
- **`replace_file` limits.** It needs write access to the resolved target folder (the temp file and the rename live there). The temp is created 0600 on unix and takes the old file's mode only after the bytes are written, so an owner-only export is never briefly world-readable; a file with no old version to copy from gets 0644 on unix (exports are meant to be shared; 0600 is only for the write), and on Windows only the read-only flag is copied from the old file, not the whole attribute word; a temp file younger than 60 s is left alone, since it may belong to another save in progress; hard links, ownership, ACLs and extended attributes of the old file are not kept (the new file is a new inode).
- **Safety backup flushing.** Each file is opened for writing (no truncate) before `sync_all`, because Windows refuses to flush a read-only handle; the folder flush after it is unix-only.
- **Game ids with U+001F.** Backup restore skips games and sessions whose appid holds `moth_core::events::sets::KEY_SEPARATOR` (one skipped line); the same constant is used by `prefs_merge`, `set_events`, `prefs_rows` and `device_settings`.
- **Lenient settings reader.** `repo::read_pairs` reads the two-column settings tables, skipping rows it cannot decode; the repo loaders and the backup share it.
- **Sync key separator.** Key parts holding U+001F are refused by `set_events::put_in` and dropped (with a report line) by `sanitise_prefs`, which also holds shelf names to `create_shelf`'s rules; the sync log joins key parts with that character.
- **Safety backup before a delete** flushes the JSON, the SQLite copy and their folder to disk before anything is wiped.
- **Copy lives in Rust.** `moth_core::connect_copy` (Steam and code-paste dialog words, the key-page address), `moth_core::data_copy` (import report counts and skipped lines, import/export toasts, the delete-done screen) and `settings_view` (import buttons, name Save label, avatar menu, disconnect toast) build every string; `SteamSetup.dialog`, `ImportOutcome.{report,toast}`, `ExportOutcome.toast` and `DeleteResult.done` carry them. `OnbStore` has `connect_flow` and `code_dialog` so the screen no longer special-cases `steam`.
- **Tones.** `settings_view::Tone` is now `game_card::Tone` (`plain`, `good`, `late`); two ts-rs types both named `Tone` had overwritten each other and the binding lacked the old `quiet`/`warn`.
- **Declined notifications.** `PermissionView.declined_note` ("Saved. Moth can't notify you until you allow notifications in Settings.") replaces the toast of a reminder/alert that was saved after "Not now" (Settings' own ask excluded).

### Import and restore reports in the reader's language (2026-12-05)

A report is built for the answer and never stored, so its skipped-row reasons and conflicts are worded when they
are made: `data_io::read_import_table_in`, `plan_sessions_in`, `playnite::parse_in`,
`prefs_merge::{sanitise_prefs_in, merge_prefs_in}` and the backup steps take the reader's language (the plain
names stay as English wrappers for tests). Rows read from a file count by name, not by the wording of their
reason. File errors keep their English so `import_file` can classify them, then put them in the reader's
language (`data_io::picked::localized`).

## Phase 11a: legacy removal

The old `files/web` UI, the mockups and `packaging/` (autostart units for the removed Python
watcher) are gone, and with them the untyped v2 backend, so one typed API remains.
Earlier sections of this file that describe the removed commands, `build_*` views, the legacy
`files/web` serving ("Art serving") or `smoke_test`/`rewind_smoke_test` are history only.

- **Removed views** (`views.rs`): `build_state`, `build_tonight`, `build_profile`, `build_stats`,
  `build_rewind`, `build_export`, `build_sessions`, `build_gaps`, plus `build_plan_data`,
  `build_watch_list`, `build_game_detail`, `build_milestones` and the helpers only they used.
  `compute_games`, `live_status`, `build_watch_status` stay.
- **Removed commands**: everything `app/src/api/tauri.ts` does not call: `get_state`, `get_tonight`,
  `get_sessions`, `get_gaps`, `respond_to_gap`, `edit_session`, `get_stats`, `get_rewind`,
  `get_export`, `get_profile`, `get_plan`, `get_pending`, `get_watch_list`, `get_watch_debug`,
  `get_rules`, `get_game`, `get_settings`, `set_settings_toggle`, `set_settings_value`, `undo`,
  the notification commands, `save_prefs`, `set_complete`, `set_endless`, `set_manual_time`,
  `track_game`, `untrack_game`, the wishlist commands, `remove_game`, `set_hide`, `set_aside`,
  `set_worth_noting`, `import_csv`, `add_game`, `upload_art`, `set_game_art`, `clear_game_art`,
  `pause_detection`, `resume_detection` (the tray still pauses and resumes through `live::Action`).
  The `art://` protocol still serves the covers `covers.rs` fills; the old manual cover upload has no
  v20 screen, so its commands went with the old UI.
- **Removed from `repo.rs`/`prefs.rs`/`bridge.rs`/`watch.rs`**: the start-keyed session writers, the
  notification and derivation-rule readers, `purge_game`, `remove_exe_path`,
  `Prefs::dismissed_gap_pairs`, `bridge::remove_pending_match`, `WatchDebug::snapshot_json`.
  (`repo::sessions_of_games` stays: `merge.rs` uses it.)
- **moth-core**: the v2 planner (`budget_plan`, `build_plan`, `pace_verdict`, the observed-rate
  functions, archetype/finish-rate/start-vs-finish/by-length) and the v2 stats views
  (`session_shape`, `lifetime_summary`, `genre_drift`, `session_trend`, `new_vs_familiar`,
  one-and-done, longest-gap, `latest_ever`, `rewind_bounds`, `totals_by_period`, ...) with their
  tests. `planner::find_gaps` stays: placement uses it.
- **Smoke bins**: `smoke_test` and `rewind_smoke_test` removed (legacy output only);
  `tonight_smoke_test`, `predict_smoke_test` and `wishlist_smoke_test` now read `views::compute_games`
  and the typed `TonightView` instead of `build_state`/`build_tonight`.

## Unmatched programs (Phase 12, `moth-core/src/unmatched.rs`, `src/pending_matches.rs`)

The watcher sees processes whose command line sits under a configured games root but matches no game
(`watch.rs::unrecognized_keys`). Each distinct folder (`/games/Heroic/Cool Game`, the "key") is a *sighting*. It used
to accumulate in `pending_matches.json`, read-modified-written by the watcher and nothing else; that file raced the
inbox that now answers it, so it is two tables, additive in `schema_v20.rs`:

- `pending_matches(key, name, example_cmdline, first_seen, last_seen, minutes_seen, run_start, run_end, run_minutes)`
  and `pending_match_runs(key, start, end, minutes)` (added in schema step 29).
  `minutes_seen` is the total over all runs; `run_*` holds the latest unbroken run (a gap over `RUN_GAP_SECONDS`, 90 s,
  starts a new one), while `pending_match_runs` keeps every run of at least a minute (capped at 200) so Add saves all of
  them as sessions instead of dropping earlier runs.
- `ignored_processes(key, ignored_at)`: remembered forever; the watcher skips these inside its transaction.
- **Other accounts' processes** (Nenad, 2026-10-30). The watcher reads each process's owner (`sysinfo` `with_user`). Another account's process is not matched or recorded unless the Settings switch "Also track games run by other accounts" (`track_other_accounts`, off by default, this device only) is on, or its command line sits inside the folder of a `local:` game in `game_dirs` (one the person added from an unmatched question or by hand; folders found by a store scan do not count, so a library shared between accounts does not record another account's play). Unmatched sightings still look at every process, so a game another account runs under the games root is asked about (Add = yes and tracks it from then on, Ignore = no, remembered). Remote Play streamer detection follows the same switch. A process whose owner cannot be read counts as the person's own.
- The key is the first path segment under the games root, spaces kept (`/games/Hollow Knight`); a program sitting directly in the root is cut at its first space, and a segment followed by a slash is cut at an argument flag (` -x`, a dash right after a space; ` - ` inside a folder name stays). A folder already known (Add, a registered program's folder) hides a process only when the folder is followed by a slash or the end, so `Hades II` is not hidden by `Hades`. Add also takes the hours it explains off a placed store-hours answer, like any other recorded play.
- Nothing is recorded while "Detect games" is off or the tray's pause window is open (`watch::detection_allowed`), the same rule the Remote Play poll follows, so Add never saves time from a window the person asked Moth not to watch. Idle time still counts towards a run: unlike a recognised game's live session, an unmatched program has no idle limit.

Why the rules are what they are:

- **One transaction per poll** (`record_sightings`, `db::write`) and the same for Add, Ignore and Undo, so a
  poll and an answer on different connections serialise instead of overwriting each other. `schema_v20::migrate`'s
  own transaction is a `db::write` (immediate) for the same reason: a deferred one that read and then wrote failed at once with
  `database is locked` when the watcher held the write lock during `db::open`.
- **Accumulation** is the old behaviour (add one poll's minutes per sighting) minus its rounding: the old code rounded
  after every addition and so counted 10 s polls as 12 s. Minutes are stored unrounded and rounded for display only.
- A key is **suppressed** if it is ignored *or* a game's `game_dirs` entry already equals it, so a poll that read the
  folders just before an answer cannot bring a just-answered program back.
- **Add learns `game_dirs`, not `exe_paths`.** The key is a folder, and the watcher already matches folders
  (`match_by_directory`); `exe_paths` needs one executable and a command line gives only a guess at it. Both tables are
  one row per game, so adding to a game that already has a folder replaces it; the picker says so and Undo puts the old
  folder back. A new game is `resolve_or_create_appid` (`local:<slug>`), refused if a game of that name exists.
- The saved session is **`auto`** (source `unmatched`): Moth watched it happen, unlike `untracked` (play Moth missed:
  store-hours placement, crash recovery). A run under a minute adds the game but saves no session, as the watcher
  itself would not.
- **Undo** (`UndoEntry::Unmatched`) removes the folder mapping (or restores the old one, only if it is still ours), the
  session by id, a game the answer created (only if it has no other sessions) and puts the pending row back; Ignore's
  undo drops the ignore row and restores the row.
- **Inbox**: one Needs-you item per program, because each is its own question with its own Add/Ignore. It only
  appears after `MIN_ASK_MINUTES` (5) in total, and only the `MAX_ASKED` (8) longest are shown, so a game root full of
  launchers cannot flood the bell. The frontend reloads when the inbox opens, as the watcher finds programs while the
  app sits open.
- **Import** (`import_legacy`, run by `db::open`): a `pending_matches.json` next to the database is merged once
  (rows already in the table win, malformed entries skipped) and renamed `.imported`; an unparsable file is renamed
  `.unreadable` and logged; the file is left alone if the import itself fails, to retry on the next open.
- Answers honour the `Wiping` flag (`resolve_unmatched`, `ignore_unmatched`).

## Store login window (`src/store_login_window.rs`, `moth-core/src/login_window.rs`)

GOG and Epic connect by signing in inside a Moth window; the code-paste dialog is only the
fallback link ("Trouble signing in? Paste a code instead"). `ConnectFlow::LoginWindow` marks the
two stores; `CodePaste` stays in the enum for the fallback's data shape and `connect_store`
/`get_store_login_url` still serve it. The Epic paste goes through `login_window::clean_epic_code`: the bare code, the page's JSON (`authorizationCode`), or an address or text holding `code=`.

**Flow.** The async command `store_login_start(store)` opens a secondary window `store-login-<id>`
("Connect GOG"/"Connect Epic", 480x720, centred, resizable, child of `main`) on `gog_login_url()`
or `epic_login_url()`. One window at a time (the same store focuses it, the other store is refused);
a wipe in progress refuses it. `store_login_cancel` closes it. Rust watches the navigations, takes
the code, exchanges it on a blocking thread with `fetch::gog_login` / `fetch::epic_login`, closes the
window and emits `store-connected` `{store, ok, message}` (`StoreConnected`, Rust copy) to `main`.
Closing the window by hand reports "Login cancelled"; ten minutes without a result closes it with
"... sign-in timed out". A `Session` claims the first outcome, so a duplicate navigation event or the
close that follows a success does nothing. Settings and onboarding listen with `onStoreConnected`,
show Rust's message as the toast and refresh.

**Security properties.**
- No IPC: `capabilities/default.json` lists `windows: ["main"]`; no capability names `store-login-*`,
  has `webviews` or `remote`, so the remote page cannot invoke any command (a test reads every
  capability file). Creating the window from Rust needs no permission.
- The code is never sent to a webview: GOG's arrives in a blocked navigation URL, Epic's in a blocked
  sentinel navigation; both are consumed in Rust. Log lines carry only a host (a test greps this
  file's `log::` lines for `code`/`url`). Errors come out of `fetch::scrub` (no URL).
- Navigation policy (`classify_navigation`, pure and tested): https only, named hosts (no IPs), no
  port, no user info, host equal to or under the store's domains (GOG: `gog.com`; Epic:
  `epicgames.com`, `hcaptcha.com`, Apple ID, Nintendo and Sony account hosts) or the shared
  identity-provider list (Google, Facebook, Steam, Microsoft/Xbox, reCAPTCHA). GOG also gets two
  exact "helper" hosts: `external-accounts.gog.com` (its third-party sign-in bridge, opened as a
  popup, which redirects through Google/Facebook/Steam/Xbox/Apple) and `challenges.cloudflare.com`
  (Cloudflare Turnstile, the sign-in page's bot check; not `cloudflare.com`, no subdomains). Epic
  does not get them. `accounts.youtube.com` (Google's session sync) was already in the shared exact
  list; `accounts.google.com` is covered by the `google.com` suffix, `apis.google.com` likewise, and
  `ssl`/`www`/`fonts.gstatic.com` are listed. `USER_CONTENT` still wins over every suffix. Everything
  else is blocked and logged by host and a fixed reason (`block_reason`). GOG's `embed.gog.com/on_login_success?...code=` is intercepted
  (strict: exact host and path, 1..=512 characters of `[A-Za-z0-9._~-]` after URL-decoding), also
  from `on_page_load` as a fallback.
- Epic puts the code in page text, not the URL (`/id/api/redirect` renders `{"authorizationCode":...}`).
  An `initialization_script` (Epic window only, top frame only, self-gated on origin
  `https://www.epicgames.com` and path `/id/api/redirect`, mirrored by the pure `should_inject`) parses
  the body and navigates to `https://moth.invalid/epic-code/<nonce>?code=...`. Rust recognises that sentinel
  (`extract_epic_code`, same strictness, nonce required; see "Security review fixes"), blocks it and exchanges the code. The script uses no
  network or messaging call (tested). A page on an allowed Epic host could also navigate to the
  sentinel and make Moth exchange a code of the attacker's choosing; the exchange then fails or signs
  Moth into a different Epic account, which is a login-CSRF risk limited to the allowed hosts. (Closed by the
  per-window nonce; see "Security review fixes".)
- Privacy: `incognito(true)` (WebKitGTK ephemeral data manager; WebView2 InPrivate), so Google/GOG/
  Epic cookies are not kept in Moth.
- Identity: on Linux `login_user_agent(os)` is a desktop Firefox string, so Google does not refuse the
  sign-in as an embedded webview. On Windows the GOG and Epic windows and their popups keep WebView2's
  own identity (`store_user_agent` is `None`): a Firefox name on a Chromium engine contradicts what the
  engine itself reports, the likely reason Cloudflare's check on GOG's page did not pass (issue 82,
  not yet confirmed on a Windows PC).
  Cloudflare asks webviews to keep their default user agent.
- Popups (`src/store_login_popup.rs`): "Continue with Google/Facebook/..." opens a `window.open`
  popup that signs in and then talks to its opener (`postMessage` / `window.opener`) before the
  opener navigates itself to the hand-off address. So `on_new_window` answers an allowed address with
  `NewWindowResponse::Create { window }`, a real child window built with
  `WebviewWindowBuilder::window_features(features)`: on Linux that makes the new WebKitGTK view a
  *related view* of the opener (shares its web context, so the ephemeral cookie store, and keeps
  `window.opener`); on Windows it reuses the opener's WebView2 environment (macOS: its
  configuration). The popup is built with the same user agent, `incognito(true)`, `parent` = the
  login window, the same `on_navigation` policy (`judge`, i.e. `classify_navigation`) and
  `on_page_load`; its label is `store-login-<id>-popup-<n>`, which no capability names (a test checks
  that no capability entry, glob included, covers it), so it has no IPC either. The pure decision is
  `classify_new_window(provider, url, open_popups)`: the allow-list plus at most `MAX_POPUPS` (2) open
  at once; a hand-off address in a popup request is handled like a navigation to it; anything else
  is `Deny`. A popup cannot open further popups. All popups close when the login window closes,
  finishes, times out or is cancelled; when a popup goes away focus returns to the login window.
- GOG "Sign in with Google" sequence: (1) main window loads `login.gog.com/auth` (previous host
  `login.gog.com`); its Turnstile iframe loads `challenges.cloudflare.com`: allowed, but helper hosts,
  identity providers and captcha frames never become the previous host (`counts_as_previous_host`:
  only the store's own sign-in hosts do), so a frame cannot hide where the window came from.
  (2) The button calls `window.open(external-accounts.gog.com/...)`: `classify_new_window` allows it
  and `NewWindowResponse::Create` builds a related-view child (keeps `window.opener`). (3) The popup
  goes external-accounts, `accounts.google.com`, `accounts.youtube.com`, back to
  `external-accounts.gog.com`; each navigation uses the same allow-list under `NavContext::popup()`
  and never updates the previous host. (3b) Google then redirects the popup to the user's *country
  domain* (`accounts.google.rs` in Serbia, `.de`, `.co.uk`, ...), sometimes via `consent.google.<tld>`
  for the cookie-consent page, and later back to `accounts.google.com` / `external-accounts.gog.com`;
  those two country hosts pass the allow-list (see "Country domains" below) and, like every
  non-store host, never become the previous host. (4) The popup closes itself (`/popup-closed` sentinel) and the
  main window continues to `auth.gog.com` (previous host `auth.gog.com`) and then
  `embed.gog.com/on_login_success?code=...`, which is honoured because the previous host is
  `login.gog.com` or `auth.gog.com` and it happens in the main window. A hand-off address in a popup
  is always blocked. Epic's sentinel/nonce flow is untouched. Tested in
  `the_gog_flow_through_a_popup_still_ends_in_a_code_from_the_main_window`.
- Login log (`logs/login.log`, hosts and fixed phrases only): `popup requested: <host>`,
  `popup created`, `popup navigation allowed|blocked: <host> (<reason>)`, `popup closed itself`,
  `popup closed`, `popup denied: <host> (<reason>)`, `navigation allowed|blocked: <host> (<reason>)`,
  `navigation to the hand-off address: <host/path>, code handed off`. Path segments that are long or
  look like parameters (`=`, `;`, `%`, `&`, `@`) print as `*`; queries, fragments and codes never
  appear (tested). If GOG sign-in still fails, send `logs/login.log` (it shows the host and reason
  of the first blocked step).
- Possible further hosts, not added: `www.recaptcha.net`/`www.google.com` are covered; Facebook's
  `static.xx.fbcdn.net`, Steam's `steamcdn-a.akamaihd.net`/`community.cloudflare.steamstatic.com`,
  Microsoft's `aadcdn.msauth.net`/`login.microsoft.com`, Apple's `appleid.apple.com`/`idmsa.apple.com`
  (Apple is allowed for Epic only) and `play.google.com` are asset or sign-in hosts a provider page
  might request; add one only if the log shows it blocking the flow.
- `window.close()` in a popup: wry's WebKitGTK handler destroys only the webview, leaving the Tauri
  window blank and open. The popup therefore gets an `initialization_script` (`popup_close_script`,
  top frame only, no network or messaging call) that replaces `window.close` with a navigation to
  `https://moth.invalid/popup-closed`; Rust recognises it (`is_popup_close`), blocks it and closes the
  popup window.
- Allow-list for the Google flow: exact `www`/`content`/`oauth2.googleapis.com` and `www`/`ssl`/`fonts.gstatic.com`
  (`apis.google.com` is under `google.com`); GOG's exact hosts are `login`, `auth`, `embed`, `www`, `menu.gog.com`
  and `gog.com`. Look-alikes (`googleapis.com.evil.test`, `evilgoogleapis.com`, ...)
  are tested as blocked. If a real flow needs another host the log shows `navigation blocked: <host>`.
- Country domains (`moth-core/src/google_domains.rs`): Google redirects a sign-in to its country
  domain, so `accounts.google.<tld>` and `consent.google.<tld>` are allowed for both stores, where
  `<tld>` is on the curated `COUNTRY_TLDS` list (189 entries, sorted; a test checks order and
  duplicates). The match is on the whole host: `www.google.rs`, other subdomains, extra labels
  (`accounts.google.rs.evil.com`, `evilaccounts.google.rs`), a trailing dot, a port or user info, an
  unlisted TLD all fail; `USER_CONTENT` is checked first and still wins. The list is Google's
  published `https://www.google.com/supported_domains` (one `.google.<tld>` per line); to regenerate,
  fetch that page by hand, strip the leading `.google.`, sort and replace the slice. A missing country
  shows in `logs/login.log` as `navigation blocked: accounts.google.<tld> (host not on the allow-list)`;
  add the TLD to the slice. If sign-in still fails, send `logs/login.log`.
- `about:` pages: `about:blank` and `about:srcdoc` (exactly, no query or fragment) are allowed as
  navigations, because the sign-in pages load them in iframes; they have no host, so they never
  become the previous host and carry no code. `window.open` is still allowed only for `about:blank`;
  `data:`, `javascript:`, `blob:` and any other `about:` stay blocked.
- GOG start URL (`fetch::gog_login_url`): `https://auth.gog.com/auth` with `client_id=46899977096215655`,
  `redirect_uri=https://embed.gog.com/on_login_success?origin=client`, `response_type=code`,
  `layout=galaxy` (was `client2`; `galaxy` is what Heroic uses). The token exchange uses the same
  redirect_uri.

**Login log** (`src/login_log.rs`, on `watch_log::append_capped`): `<app folder>/logs/login.log`,
128 KiB cap, one rotated copy `login.log.1`. One line per event, `<ISO timestamp> <store> <text>`,
with event kinds and hosts only (host and path for page loads; a path segment over 24 characters
shows as `*`; never a query, fragment, code, token or cookie, and a test greps the source for it):

```
2026-10-14T20:01:02+02:00 gog window opened
2026-10-14T20:01:03+02:00 gog navigation allowed: auth.gog.com
2026-10-14T20:01:03+02:00 gog page started: auth.gog.com/auth
2026-10-14T20:01:05+02:00 gog page loaded: login.gog.com/
2026-10-14T20:01:09+02:00 gog popup requested: accounts.google.com
2026-10-14T20:01:09+02:00 gog popup created
2026-10-14T20:01:20+02:00 gog popup closed itself
2026-10-14T20:01:21+02:00 gog navigation to the hand-off address: embed.gog.com/on_login_success
2026-10-14T20:01:21+02:00 gog code intercepted, exchange started
2026-10-14T20:01:22+02:00 gog exchange succeeded
```

Other lines: `navigation blocked: <host>`, `popup denied: <host>`, `popup could not be created: <error>`,
`landed on the hand-off host, waiting for a code: <host/path>`, `no code arrived from the hand-off
page`, `hand-off address without a usable code: <host/path>`, `exchange failed: <error>`, `closed by
the user`, `timed out`. The UI's failure messages end with "See logs/login.log.".

**When the token exchange fails.** The log shows, in order, `code length <N>` (characters only),
`redirect has origin: yes|no` (GOG; whether the hand-off address had `origin=client`; no other query
field is logged), then `exchange failed: HTTP 400 Bad Request (<error>: <description>)`. The reason
comes from `moth_core::token_error::token_error_reason`: only the first 4 KB of the answer is read; if
it is JSON, `error` and `error_description` (Epic: `errorMessage`) are each cut to 120 characters and
limited to `[A-Za-z0-9 _.,:'()/-]` (anything else becomes `?`); a field containing the code, the
pasted text, the client secret or the text `access_token`/`refresh_token` is replaced by `[removed]`;
a body that is not JSON (HTML, empty) gives the status alone. Network errors still go through
`fetch::scrub`. The same text is the UI message (`... sign-in failed: <reason> See logs/login.log.`).
Send back the `code length`, `redirect has origin` and `exchange failed` lines. GOG and Epic calls
(login, refresh, library, catalog) use `fetch::http_client()`, which sends
`User-Agent: Moth/<version> (+https://github.com/GetMoth/Moth)`; Heroic's gogdl also names
itself, and a client with no User-Agent may be turned away by GOG's bot filter. The exchange
functions have base-URL seams (`gog_login_at`, `epic_login_at`) so tests use `stub_http`.

**Why every GOG exchange once answered 400 (2026-10-15):** `GOG_CLIENT_SECRET` had been mistyped when `fetch.py` was ported (63 characters, wrong in the middle), so GOG refused every code. The value is GOG Galaxy's public client credential, the same one Heroic's `gogdl` uses; a unit test now checks the id and secret have the shape GOG issues (17 digits, 64 hex characters).

**Hand-off detection.** Besides `on_navigation`, `on_page_load` (start) checks the address for a
code. When a page finishes on `embed.gog.com` (any path) or Epic's redirect page in the login
window itself (a popup's pages are never checked, and each page start there still moves the shared
page counter) and no code has been taken, and the window has not moved on within 8 s, the sign-in ends with "GOG didn't send a
login code. Try again, or paste a code instead." (the paste fallback is the "Trouble signing in?"
link on the waiting card).

**Verified offline:** the pure rules (allow-list, look-alikes, popup limit, popup-close sentinel, log
redaction, GOG URL parameters) by unit tests; that the Rust code compiles and lints on Linux; that
Tauri 2.12 / wry 0.57 expose `window_features` / `NewWindowResponse::Create` with the related-view
(Linux) and shared-environment (Windows) mechanism, read from their source.

**Not verifiable offline** (no real GOG, Epic or Google page was contacted, no window was opened):
that each store's actual login pages stay within the host lists (a missing host shows as `navigation
blocked: <host>`); that Google/Facebook accept the Firefox user agent (on Windows: WebView2's own); that WebKitGTK reports the
server redirect to `on_login_success` to `on_navigation` (the `on_page_load` check and the landing
check are the fallbacks); that the popup really keeps `window.opener` and the ephemeral cookies on
WebKitGTK, and on Windows that WebView2 accepts an InPrivate popup created from the opener's
environment; that `window.close` can be replaced before the page calls it; incognito on macOS;
Epic's redirect page still rendering that JSON; Wayland focus behaviour of child windows. The Rust
window code (not the pure rules) has no automated test beyond the label, capability, popup-counting
and log-redaction checks. If a flow still fails, `logs/login.log` shows how far it got.

## Background sync, rarity and health chips (Phase 12, `sync.rs`, `sync_control.rs`, `library_update.rs`, `steam_stats.rs`, `sync_state.rs`)

**Why it is shaped this way.** The library sync used to be one synchronous command that blocked the
UI thread for the whole fetch. With rarity it is ~140 Steam calls on a first run, so it now runs on a
worker (`tauri::async_runtime::spawn_blocking`), reports progress, can be cancelled and keeps what it
fetched. The Gate 1 decision "block the sync until rarity is done" still holds: the sync is not
finished (and no "synced" time is recorded) until the percentages are in, but the UI stays alive and
the work is resumable. Nenad's answer of 2026-11-03 narrows it: one game whose percentages keep failing is
skipped (it stays stale and is asked again next sync, `rarity_failed` counts it) and the rest of the sync
finishes with no error; only a failed player pass (`failed`) or an abort marks Steam failed.

- **Commands** (`sync.rs`): `sync_library` (every connected cloud store), `sync_store(store)` (`steam`,
  `gog`, `epic`, `itch`, `xbox`, `local`; `hoyoverse` is accepted as a legacy alias for `local`) and
  `cancel_sync`. Both syncs return a typed `SyncSummary` (`moth-core/src/sync.rs`, which also owns all
  the copy: progress text, toast, notes, "synced 4 min ago"). `sync::run(env, scope, emit)` is plain
  Rust so tests drive it against a local stub server; the commands only add the worker thread and the
  `sync-progress` event.
- **One at a time.** `SyncControl` (Tauri state) hands out one `RunGuard`; a second request returns
  `SyncSummary { outcome: "already_running" }`, not an error. Dropping the guard frees the slot and
  clears the Cancel flag, so a Cancel pressed after a sync ends can never stop the next one.
- **Cancel and wipe share a `Gate`.** Every network loop (library per store, per-game achievements,
  rarity, appdetails, art, GOG achievements) calls `gate.check()` between calls. `Cancelled` keeps the
  cache and returns `outcome: "cancelled"`; `Wiping` (Delete all data) stops at once, writes nothing and
  the sync returns the "deleting its data" error. Cancel is only observed *between* calls, so it can
  take up to one request timeout (12 s) to land.
- **Progress** (`sync-progress`): `{store, phase: library|achievements|rarity|art, done, total, text, chip}`.
  The library phase has no total. Once a store's library is read, `Run::tell_counts` sends one library event per
  fetched store with `done` = the games it sent (`store` is that store's id), so a page waiting on the import can
  say "412 games from Steam so far" (`app/src/components/PageLoading.tsx`). Rarity is its own pass so "Rarity 31 of 72" is honest; the Steam
  achievement pass comes first and only games that turned out to have achievements enter the rarity pass.
- **Resume = the cache.** `achievements.json` is saved every 10 games (write-then-rename) and when the
  pass stops for any reason except a wipe. The next sync skips: a game whose unlocks were fetched
  today; a game confirmed to have no achievements within 30 days; a game whose global percentages are
  under 30 days old. A private-profile game is retried on every sync (the person may have made the
  profile public). An entry written before rarity existed has no `list` and is fetched again even if
  it is dated today. A run of 5 failed calls in a row ends the pass ("Steam stopped answering"):
  without it a dead network would cost 140 timeouts.
- **Library merge.** `update_library(conn, env, account, scope)` fetches each store in scope through
  `fetch_store_library` and merges the result into `owned_games`, replacing only the rows of stores
  that were read successfully. This fixes a latent bug: a failed GOG/Epic fetch used to delete that
  store's rows, because the merge started from nothing. A per-store sync therefore never touches
  another store's rows, and a failed store keeps what it had. Steam, GOG and Epic still share the
  SteamID `store_account` bucket, so those scopes need the linked Steam account (a legacy `steam_id` in config.json still works until moved). itch.io
  and Xbox have their own buckets and do not (see "itch.io and Xbox connectors").
- **Per-store scope.** Steam: library, hours (HLTB), genres/release dates, achievements + rarity, art,
  profile name. GOG: library, HLTB for GOG games, GOG achievements. Epic: library, HLTB, art. Local:
  counts the hand-registered games and records the time; no network. HLTB runs for the games of the
  store in scope only.
- **`achievements.json` format**, backward compatible (old readers only look at `unlocked`, `total`,
  `history`): `{ "<appid>": { "unlocked": n, "total": n, "fetched_at": "YYYY-MM-DD", "history": [...],
  "list": [{ "id": "ACH_X", "unlocked": true, "percent": 4.2 | null }], "percent_fetched_at":
  "YYYY-MM-DD" | null } }`. Games with nothing to track are `{ "unlocked": null, "total": null,
  "fetched_at", "status": "none" | "private" }`. `percent` is the global unlock percentage from the
  unauthenticated `GetGlobalAchievementPercentagesForApp/v2` (a string `percent`, as v1 returns, is
  also read). `steam_stats::parse_list` reads a stored entry, `moth_core::achievements::from_stored`
  maps it to `Achievement` lists (percentages outside 0 to 100 count as unknown), and
  `library::card_achievements` (bands, "Rarest you have", "next easiest") and Rewind chapter 11
  ("Your rarest: 3.2% of players") consume them.
- **403 means private.** Steam answers 403 for a private profile and also for a bad key, and the two
  cannot be told apart from the status (the body differs only in wording). Both are recorded as
  `status: "private"` and noted ("12 games have private achievements") rather than failing the sync.
  A wrong key shows up properly in the library step, which does fail.
- **Secrets.** Every request goes through `fetch::scrub` (reqwest puts the URL, key included, in its
  error text). Failure text shown to the person or stored for the chip is `short_reason`: first line,
  80 characters. Steam stub tests assert the key never appears in errors or in `store_sync.last_error`.
- **Health chips** (`store_sync` table: `store`, `last_sync_at`, `last_error`; additive in
  `schema_v20.rs`, no migration of existing data). A successful sync of a store records its time and
  clears its error; a failed one keeps the old time and stores the short reason; a cancelled sync
  records nothing. `StoreIn { days_since_sync, last_error }` feeds `settings_view::stores::health`:
  last error first ("Needs attention · <reason>"), then more than 7 days stale ("Not synced in N
  days"), then store-hours differences ("N games to review"), else "In sync". While a sync runs the
  progress event's `chip` ("Syncing…") replaces it in the UI. Steam falls back to its newest library
  snapshot until the first sync that records a time.
- **Not verifiable offline.** That `GetPlayerAchievements` really answers 403 for private profiles
  and 400 for games without stats today, the `percent` types of `GetGlobalAchievementPercentagesForApp`
  v2 on live data, Steam's rate limit at 120 ms between calls over 140 requests, and GOG/Epic token
  refresh failures (the library step reports them as "couldn't refresh the sign-in").
- **Tests.** `steam_stats/tests.rs` and `sync/tests.rs` use `stub_http.rs` (a local server, no real
  network): rarity stored, 30-day cache, private/no-stats skipped, cancel then resume, wipe, scrub, old
  count-only files, ordering, per-store isolation, already-running. `examples/rarity_smoke_test.rs` is
  an offline manual run on a scratch copy (`MOTH_SMOKE_DATA_DIR` points `common::Scratch` at a prepared
  folder instead of the real data) that prints the card and chapter 11 text; it seeds synthetic
  percentages into the copy when no sync has fetched any.

## itch.io and Xbox connectors (Phase 12, `itch.rs`, `xbox.rs`, `key_connector.rs`, `key_http.rs`, `moth-core/src/{api_key,itch,xbox}.rs`)

**Status.** Built and tested against a local stub server only. They cannot be tested against real
accounts here, and by Nenad's decision both stay inactive until he connects them: the active stores
remain Local, Steam, GOG and Epic. No new unofficial endpoints are used.

**Why a key and not a login.** itch.io has an official API key page; Xbox has no public library API at
all, so Moth goes through OpenXBL (xbl.io), a third-party gateway whose terms and rate limits (the free
tier is about 150 calls an hour; a sync makes one) are its own. The dialog says so before the key is
pasted.

| | itch.io | Xbox via OpenXBL |
|---|---|---|
| Key from | itch.io/user/settings/api-keys | xbl.io |
| Header | `Authorization: Bearer <key>` | `X-Authorization: <key>` |
| Validate (one call at connect, the one network exception like Steam's) | `GET https://api.itch.io/profile` | `GET https://xbl.io/api/v2/account` |
| Library | `GET /profile/owned-keys?page=N`, page by page | `GET /achievements` (titles with achievement counts) |
| Appid | `itch:<game id>` | `xbox:<titleId>` |
| `linked_accounts` row | `("itch", user id)` | `("xbox", xuid)` |
| `owned_games` bucket (`store_account`) | `itch:<user id>` | `xbox:<xuid>` |
| Lifetime playtime | none (0) | only if OpenXBL returns a plausible number, else the last known figure |

The key is only ever in a header marked sensitive, never in a URL (the Gate 2 note that itch.io's key sits
in the URL path is superseded: the Bearer header is used). Redirects are not followed, so a custom header
can never reach another host. A failed call becomes a `Failure` variant (`key_http.rs`), turned into a
fixed sentence by `moth_core::api_key` ("itch.io rejected this key. Check it was copied whole.");
reqwest's own error text, which holds the URL, never reaches the page, a log or `store_sync.last_error`.
Tests assert the key is absent from every request line, every error and the recorded chip text.

**Response shapes assumed, and not verified against the live services.**
- itch.io: `/profile` is `{"user": {"id", "username"}}`; `owned-keys` pages are
  `{"owned_keys": [{"game_id", "game": {"id", "title", ...}}]}`. A key without a game id or title is
  skipped; a game owned twice (a bundle and a purchase) counts once. The read ends at an empty page (a
  whole read), after `STALL_PAGES` (3) pages in a row that add no new game (a server that ignores `page`
  would otherwise loop; a page of repeats alone does not end it), at a later page that is not an
  owned-keys list, or at 200 pages (10,000 keys at 50 a page, an assumed page size): those four are
  partial reads. See "Completeness" below. `cover_url` is ignored: covers are generated placeholders and
  Moth never hotlinks another site's images.
- OpenXBL: `/account` is the Xbox profile document (`profileUsers[0].id` = xuid and a `Gamertag` setting)
  or a flat `{"xuid","gamertag"}`; `/achievements` is `{"titles": [...]}` (or a bare array) with
  `titleId` (string or number), `name`, and `achievement {currentAchievements, totalAchievements, ...}`.
  The list is assumed to arrive whole (no continuation token is followed). Minutes played are read from
  the first plausible of `minutesPlayed`, `MinutesPlayed`, `timePlayed` (read as minutes: the unit is a
  guess), a `MinutesPlayed` entry of a `stats` list, or `titleHistory.minutesPlayed`. Each source is
  range-checked on its own, so an absurd value in one never hides a good one in another. Negative, NaN,
  non-numeric and absurd (over 5,000,000 minutes) values mean "not reported": `XboxTitle.minutes` is
  `None`, which is unknown and never zero hours (see "Completeness"). A title without an id or name is
  skipped from the list; one that has an id but no name is `unreadable`.
- **What Nenad must check with a real account:** that `/achievements` is the right endpoint, that a
  title count and a gamertag come back, whether any minutes field exists and in what unit, and whether
  Game Pass titles or apps (non-games) appear in the list.

**Completeness (2026-10-17, `update_key_store`, `unofficial::key_library_apply`).** A key-store sync used
to replace the whole bucket with whatever it parsed. Now the read says how it ended. A whole, non-empty
list replaces the bucket (rows for entries the store listed but could not read, an itch key without a
title or an Xbox title without a name, are carried over from the saved rows, never removed). A partial
read (itch: page cap, stalled pages, a later page of another shape) only adds and updates: saved rows
stay, and the snapshot lists only the games the read itself carried. An answer that lists no games while games are saved
is refused, and so is an answer of an unknown shape (OpenXBL `{}` or an error object with HTTP 200; itch's
first page without `owned_keys`): `parse_titles` / `parse_owned_keys` return `None` for those instead of
an empty list, the sync becomes a failure with the store's usual "answer wasn't understood" sentence, and
the rows, hours and snapshot stay untouched. An empty list over an empty bucket is just an empty library.
Xbox minutes go through `store_playtime::settle` like Epic and GOG: a reported value replaces (even when
lower), a title that reports none (or 0) keeps its last known minutes, so one sync without
`minutesPlayed` never zeroes the hours or dips the snapshot. The log (`sync.log`) gets a counts-only line
for a partial read or a refused answer.

**Secrets.** `key_connector.rs`. The key is shape-checked (`api_key::check_key`: 16 to 128 letters, digits,
`-`, `_`, `.`, which also keeps control characters out of a header), tested with the one call, then saved as
`itch_auth.json` / `xbox_auth.json` in the data folder (`{"api_key","user_id","username"}`, mode 600, temp
file + rename). Commands `set_store_key(store, key)` (itch or xbox only; anything else is refused) and
`get_store_setup(store)` return `KeyStoreSetup { connected, masked_key: "•••• 1234", account, dialog }`;
the key is write-only. `KeyAuth` has a hand-written `Debug` that prints `<hidden>`. The files are on
`delete_all`'s allow-list (so Delete all data removes them) and no export, backup, CSV or the
delete-time backup reads them (tests plant fake keys and grep every output). Replacing a key with
another account's updates the link; the old account's rows stay in the database but are not shown.

**Disconnect** (`disconnect.rs` + `key_connector::disconnect`): removes the key file and the
`linked_accounts` row; every `owned_games` row, snapshot and session stays, so connecting the same account
again brings the library back (the same trade as Steam's disconnect). The toast says so.

**Sync** (`library_update::update_key_store`, driven by `sync::Run::key_store_libraries`):
`sync_store("itch" | "xbox")` and the full sync include a key store only when its key file exists; a
store that is not connected is refused for a single sync ("itch.io isn't connected yet.") and ignored by
the full sync. A full sync with no Steam account but a key store connected skips the Steam bucket instead
of failing on "no steam_id". Each store's result replaces only that store's bucket, after a final
Cancel/`Wiping` check; a read stopped between itch.io pages, or that fails, saves nothing and keeps the
old rows (a partial itch.io library is never written), so resuming just reads again. Xbox's counts go to
`achievements.json` in the shared shape (`unlocked`, `total`, `fetched_at`, `history`), only for titles that
have a count, and are skipped on a wipe; since G4 the per-achievement list with rarity is fetched per title
and kept across count refreshes (see "Console achievements"). A
snapshot is recorded per bucket, so the store-hours check, "first seen" dates and Year see Xbox like Steam.
No HLTB lookup, genre fetch or cover download is done for these games (cover cache stays Steam-only and
Play falls back to the timer, from `Store::facts()`).

**Everything that listed "the Steam account's games" now lists every connected account.**
`repo::shown_buckets(conn, steam_id)` (Steam's id plus the linked itch.io/Xbox buckets) is read by
`views::merged_owned` (Library, Tonight, game cards, stats), `data_io::known_games` (CSV matching),
`placement::Loaded` (store-hours questions: one `StoreHistory` per account, labelled "Steam" / "Xbox") and
`year::acquired_by_copy`. The per-copy rule "never add imported and store hours" is unchanged: it lives in
`moth_core::data_io::played_hours` and applies to a copy by its `store_minutes`. While there,
`planner::find_gaps` was found to ignore every non-Steam appid, which would have left Xbox minutes out of
the store-hours questions; it now asks `stores::reports_lifetime_playtime`.

**Settings and onboarding.** `ConnectFlow::ApiKey` (`settings_view/stores.rs`); itch.io and Xbox are
`Kind::Cloud(ApiKey)` rows: Connect, then Sync now, Change key and Disconnect. The dialog's words come from
`connect_copy::api_key_dialog` (via `get_store_setup`, with the mask in its "saved" line); the shared
`KeyDialogView.tsx` renders it for Steam and for the key stores, so TypeScript has no copy. An Xbox row
that has games but none with hours says "Games and achievements only". The stores with no usable API
(PlayStation, Nintendo, Battle.net, EA, Ubisoft, Riot, Humble, Google Play, Apple Arcade, Meta Quest,
Amazon Games) stay "Log by hand" with a one-line reason each, written in Rust, and no Connect button.
The reasons are Moth's reading of what each service offers as of 2026-10; they are not checked against
the services' current terms.

**Tests.** `sync/key_tests.rs` (stub server: itch.io pagination and de-duplication, a server ignoring
`page`, the key only in a header and never in a request line, rejection with the library kept and the chip
marked, Xbox minutes/no minutes/achievement entries and the store-hours check, 401/500, not connected,
only-connected full sync, per-store replacement of its own bucket only, Cancel between pages then resume,
Wiping before and during), `key_connector/tests.rs` (connect, mask, mode 600, no write on failure, wipe,
disconnect keeps data), `key_http.rs`, `views.rs`/`data_io.rs`/`placement.rs` (accounts included, an
unlinked one not), `delete_all.rs` and `data_io.rs` (planted keys removed / never exported), the
`moth-core` parsers, and the frontend dialog flows. `examples/connectors_smoke_test.rs` is an offline run on a
scratch copy (`MOTH_SMOKE_DATA_DIR` for a dry run): it prints the Stores rows as copied, with fake keys and
accounts planted, and after disconnecting.

### Health cleanup after Phases 10-12 (behaviour unchanged)

- `delete_all::check_roots` is a table (`REFUSALS`) of predicate + message pairs checked in order; the first that applies refuses. The order is part of the contract: shape of the data folder, config name, backup overlap, symlink, then the database.
- `secret_file::save_atomically` is the one writer of files that hold a secret (mode 600, temp file then rename); `secrets` and `steam_setup` use it.
- `perf_views.rs` is an ignored test that times the read views on a copy of real data: `MOTH_PERF_DATA=<folder holding moth.sqlite3> cargo test --lib perf_views -- --ignored --nocapture` (add `MOTH_PERF_KEYCHAIN=1` to go through the system keychain; build it with `CARGO_PROFILE_TEST_OPT_LEVEL=2` in a scratch `CARGO_TARGET_DIR`, debug numbers are about 5x slower). Never point it at the live data folder: it opens the database for writing.
- `secrets` keeps each answer the system keychain gave (present or absent, never locked or failed) for 5 minutes (`READ_FRESH`), keyed by path and keychain id. On Linux every keychain read opens its own encrypted Secret Service session (5 to 15 ms), and the 60 s Settings poll alone asked about 10 of them (`settings::connections` plus the key checks), so a Settings view spent about 110 ms on the keychain. A write or delete through `secrets` drops that entry under the same lock, Delete all and the start-up sweep drop all of them, and plain-file and Android sealed-file reads are never kept. The trade-off: a change made outside Moth (an entry removed in Seahorse, a keyring locked by hand) shows within 5 minutes instead of at once, and the secret's bytes stay in Moth's memory that long.
- `moth-core/src/json_read.rs` holds the defensive JSON readers `itch.rs` and `xbox.rs` share (`scalar_text`, `clean_text`); each store keeps its own id rule on top.
- `data_io::apply_plan` keeps a `Run` (summary + `Ledger` of what the undo must reverse) that `resolve_target` and `write_hours` update; `finish` takes the prefs pair and the ledger.
- `steam_stats` runs both passes through `Pass::drive`; a pass only says which games are due and how to fetch and record one.
- `pending_matches::free_sibling` never panics: when every numbered name is taken it falls back to a name with the process id.
- Left as they were: `settings_view::stores::row` (5 parameters, each a distinct catalog field, reads clearly) and the per-step `data_io` fns taking `conn` plus a `Run`.

## Steam library from the PC (`moth-core/src/installed/steam_local.rs`, `src/steam_local_read.rs`, `library_update.rs`, 2026-12-05)

**Key route with nothing usable (2026-12-08).** When a saved key answers with an error (private game details, an unreadable or refused answer, no network), the failure is still recorded and shown, and Steam's files on this PC are applied in the same run (`library_update::local_over_saved`): hours only go up, new local games are added, no saved Steam row or family tag is removed. An answer Moth cannot read still marks Steam as changed, and later runs skip it as before.

A person with Steam on this PC gets their library with hours and no key: Moth reads Steam's own files.
Only four are opened: `config/loginusers.vdf` (accounts, most recent first by `Timestamp`; the login name
is never taken), `userdata/<account>/config/localconfig.vdf` (`apps` block: `Playtime` minutes = the
account total, matching the key's list to the minute on 59 of 61 games measured), `appcache/appinfo.vdf`
(names and types; formats 28 and 29, anything else gives up and the key path is used) and the folder names
in `appcache/librarycache`. `config.vdf`, `ssfn*` and `licensecache` are never opened. The reader is pure
in `moth-core` (bytes in, plain data out, fuzzed with truncated input); `steam_local_read.rs` is the thin
file layer and reuses `installed_scan`'s Steam roots (including the Windows registry path).

The cache lists owned and family-shared games alike and nothing local tells them apart. So:
- **No key:** every game found is playable and untagged (`local_steam_library`).
- **Several accounts on the PC:** only games the picked account has played are listed, so the read is partial:
  saved rows are kept, games are only added and hours only go up (`LibraryEnv::steam_local_partial`), and family
  tags already stored stay.
- **With a key:** the key's list is the owned set. A local game it does not list is added and marked
  `owned_games.family_shared = 1` (schema step 26), and the card shows it as Shared. A device without
  Steam keeps the rows already marked, so a sync there does not drop them (`family_shared`).
- Hours of a game the key lists stay the key's; shared games use the local `Playtime`.

Not measured, so not claimed: Flatpak and Deck paths, Windows paths on a real machine, how fresh
`localconfig` is while Steam is closed.

**Non-Steam games added to Steam (`moth-core/src/installed/steam_shortcuts.rs`, `read_shortcuts`, 2026-12-10).**
`userdata/<account>/config/shortcuts.vdf` (binary key-values, the same types as `appinfo.vdf` without a string
table) lists what the person added with "Add a Non-Steam Game": name, program, start folder, launch options and
`LastPlayTime`. Hidden and nameless entries are left out; an entry from before Steam stored `appid` gets Steam's old
id (CRC-32 of the quoted program and the name, high bit set). Play time comes from the same account's
`localconfig.vdf`, keyed by the 32-bit shortcut id or by the 64-bit game id (`appid << 32 | 0x02000000`); both
read as the same key in `steam_local::playtimes`. No entry is 0 minutes, and the later of the two last-played times
is kept. The reader opens nothing beyond those two files of the picked account and gives an empty list for a
missing or damaged file, or when the linked account is not on this PC (never another account's file in its place).

**Shortcut hours on the library (0.1.3, `steam_shortcuts::baselines`, `imported_hours::record_steam_shortcuts`).**
Nenad, 2026-12-10: a matched shortcut's Steam hours count on the game it names. Each Steam refresh that may read this
PC (`read_this_pc`, Steam linked, in scope and on, the same switches as the local library read) reads the linked
account's shortcuts after the library update. A shortcut counts only when its name (`emulation::name_key`: trimmed,
lower case, NFC) is the name of exactly one game in the shown library and of no other shortcut, that game has no store
total of its own and no imported number yet (spreadsheet, backup, phone, an earlier shortcut read), and Steam counted
more than Moth recorded. The game then gets an `imported_hours` row with source `steam_shortcut`: Steam's minutes less
Moth's own sessions of that game, so a session played through the shortcut is not counted twice. Like the phone's
baseline it is written once and never raised; play after that counts through Moth's sessions, and `played_hours` adds
the two on the no-store path (a store total still wins). Emulators and launchers match no game name and are left
alone. Nothing on a real Deck has been measured.

**First-run step (`first_run_steam.rs`).** `first_run_steam_library` / `_rescan` return one `SteamLibraryRead`
(state found, several accounts, no account, installed only, nothing; every account on the PC with name and
days since sign-in, never totals per account because the PC may be shared; game count, total minutes, installed
count, nine cover ids and the key status). `_pick` keeps the chosen account in memory until first run ends,
`_choose_folder` takes a Steam folder only if it holds Steam's files and remembers it in `data_dir/steam_folder`
(sync reads it too, `remembered_folder`), `_accept` links the account with `steam_setup::connect_local` (no
key, no marker, same cloud-game move as a key connect) and `_skip` forgets the pick and, when this run's
`_accept` linked an account where none was linked, disconnects it again (not when a key or sign-in was added since;
the memory ends with the app, and "Skip setup" and pairing leave Steam as it is). The memory is tied to the run's
`started_at`, so a replayed setup never takes back a link from an earlier run, and accepting a second account in the
same run moves the memory to it. Taking back also removes the Steam rows the import wrote after the accept from
`owned_games` and `shared_games`, so a phone paired later does not receive skipped games; rows that were there before
the accept stay, as do snapshots. A `shared_games` row is also kept when it is still listed and another device wrote its name or minutes last, because
deleting it would send the delete to that device; a removal, or minutes left behind by a game no longer listed, keeps
nothing. A kept row loses what the import added: one that was there before gets its name and minutes from the accept
back, and one another device wrote gets that device's logged name and minutes. Minutes a peer already received stay
raised there, since `shared_minutes` only ever goes up. The installed count covers every
folder in `libraryfolders.vdf`. The account's login name
is never read and no file is written in Steam's folders.

## First run: the Steam library step (desktop, `SteamLibrary.tsx`, `first_run/steam_library.rs`, 2026-12-06)

Approved design: `steamlib-mock/DESIGN.md` (Nenad's decisions of 2026-12-06). The step is `Step::SteamLibrary`, stored
ordinal 11 and third in the flow (`hello → profile → steam_library → stores → …`), so the desktop dots read "Step 3 of 8".

- **Stored ordinals (round S1, C5).** `Step::BY_ORDINAL` is `[Option<Step>; 12]`: 0 to 8 as before, 9 and 10 `None`,
  11 `SteamLibrary`. The phone-onboarding branch (moth-phone) stores `Sync` as 9 and `PhoneGames` as 10, so the two
  branches no longer share a number. At merge time the resolution is: put `Some(Self::Sync)` and
  `Some(Self::PhoneGames)` into slots 9 and 10 (the array keeps its length 12), add `"sync", "phone_games"` in the
  same two places in `STEP_ORDER` (`steps.ts`), give `Sync | PhoneGames` rank 0 next to Hello, keep `SteamLibrary => 2`
  and `other => ordinal() + 2` in `rank()`, add `Sync | PhoneGames => 0` to `dot(desktop)`, and `SteamLibrary =>
  Stores` to the phone's `phone_resume`. `MAX_STEP` is `Step::MAX_ORDINAL` (`BY_ORDINAL.len() - 1`), never a literal,
  and `first_run_state::validate` refuses an ordinal with no step, so a gap cannot be written. Two tests hold the
  lists together: moth-core's fixture test writes `BY_ORDINAL` to `app/src/api/fixtures/first_run/step_order.json`
  and `steps.test.ts` compares `STEP_ORDER` with it, so a resolution that orders them differently fails. A stored 11
  on Android resumes on Stores (`resumeStep`: the first step at or after the Steam step's flow place).
- **Phone or desktop is the platform, never the window width.** In the app the step list comes from Rust's
  `desktop` flag (the build target), so a narrow desktop window still gets the desktop flow with this step. The browser
  fixture follows the same rule: `?platform=android` makes the preview the Android build (no step, `shared_phone`
  dots, phone platform hint); without it first run is the desktop flow at any width. `fixturePhone()` (the preview's
  platform hint for the rest of the app) reads `?platform=android|desktop` first and only falls back to the 720px
  layout guess when the parameter is absent, so a narrow first-run preview of the phone takes `?platform=android`.
  The phone branch picks its phone run with `usePhone({ mobile: narrow })`, which needs Rust's phone hint as well, so it
  already follows the platform in the app; when it merges, its fixture must drop its own width test for the same flag.

- **Desktop only.** Steam's files are never on a phone, and a phone's Steam library comes from the paired PC. So
  `first_run::steps(case, desktop)` and `shared_copy(lang, desktop)` take a `desktop` flag: `onboarding.rs` passes
  `!cfg!(target_os = "android")` (`FirstRunInput.desktop`). On Android the step is not in `steps`, there are seven dots
  and no `SteamLibrary` dot row. `Step::dot(desktop)` moves Stores and everything after it one dot right on a desktop.
  The browser fixture stands in for the phone with `?platform=android`: it drops the step from `steps` and serves
  `shared_phone`.
- **Why its own step and not a Stores tile.** The read finishes before the screen opens, so the first thing after
  Profile is the person's own games and hours (highlight colour, the key numbers). Choosing between accounts, saying
  why nothing was found and offering a key each need a full screen with a way forward, and a tile among nine has no
  room for them. Stores keeps its job: once accepted, its Steam tile is already connected.
- **Scenes** follow `SteamLibraryRead.state`: found, several accounts, no account, installed only, nothing. Every
  scene has a forward button that needs nothing typed (Continue, Skip for now, None of these are mine, Continue
  without Steam), so first run still completes with every step skipped. Continue on *found* and Use this account
  call `first_run_steam_accept`; every other forward button calls `first_run_steam_skip`. Installed only has no
  account to link (`chosen` is none), so its Continue goes on without adding anything; the installed scan brings
  those games in as it does today.
- **Several accounts** show the display name and the last sign-in only, never games or hours, because the PC may be
  shared (decision 2). A choice calls `first_run_steam_pick`, which turns the read into *found* for that account; the
  page keeps the account list on screen until Use this account, so the side covers follow the choice.
- **Nothing** has its own screen (decision 3) with Choose the Steam folder. A refused folder shows
  "That folder doesn't hold a Steam library." from the copy, not the command's English error.
- **No account** offers Open Steam (`open_steam_client`, which hands `steam://open/main` to the system; `open_link`
  takes web links only) and Look again; the window regaining focus reads Steam's files again, as the private-details
  retry on Stores does. A Rust test asserts it opens exactly `steam://open/main`; `command_names` holds its
  registration to the adapter.
  `open_steam_client` lives in `onboarding.rs` and is registered in `lib.rs`. It is the one command this step adds to the
  backend contract (Moth Main's `first_run_steam_*` commands had no way to start the Steam client).
- **Key box** (decision 5): optional, under the main action. With an account (`chosen`) the key is typed in place and
  tested as it lands (paste, or 32 characters typed) with `set_steam_credentials(key, chosen)`, so the SteamID is never
  typed. Without one (no account, nothing, installed only) Add a key opens the existing Steam key dialog. The box is
  quiet and sits under the main action because the key is never the way in. Only an `invalid` error (Steam's 401/403,
  a key or SteamID of the wrong shape) shows "Steam refused this key"; any other failure (offline, Steam down, the
  connector off, a wipe, a key that could not be saved) toasts its own translated message and keeps the field.
  Saving a key only tests and stores it (`steam_setup::connect`); nothing imports the owned list, so right after the
  save Rust's `key_status` counts 0 owned and 0 shared. The step therefore starts the same Steam refresh as Settings ›
  Stores (`useSync().start("steam")`, which calls `sync_store`), shows "Reading your Steam library…" in the box, and
  when that refresh ends (`start`'s `onEnd`, which also fires when the step joins a refresh already running) reads
  `first_run_steam_library` again. Only then does `key.state` *added* show how many games are the person's and how
  many are shared. `SteamKeyState` has *private* (since the Moth Main merge 23bebb21): `key_status` reports it when
  the stored Steam sync error is the private-profile one, which only a refresh writes; so the private box appears
  after that same refresh, and its Try again starts another refresh and reads again when it ends, not only when the
  window regains focus. The dev fixture behaves the same: a saved key counts 0 until a `sync_store("steam")` ends.
- **Words.** The fixed words are `FirstRunCopy.steam_library` (`first_run::steam_library_copy`). Counts that come with
  the read (games, hours, installed games, days since a sign-in, owned and shared games) are worded on the page with
  `tp`, the UI twin of `tr_plural`, because `SteamLibraryRead` carries numbers and no words. Hours are the read's
  minutes over 60, rounded. The several-accounts line is count-free ("More than one Steam account…") so it needs no
  number word. The last sign-in reads as the design has it: "Signed in today", days up to 13, weeks (days / 7,
  rounded) from 14 to 59 days, months (days / 30, whole) up to 364, then "Signed in last year" (`signed_in_today` and
  `signed_in_last_year` come with the copy; the counted forms are ui plural keys). No relative-time helper in moth-core
  or the frontend had these steps (`relative_age` stops at days, `ago_text` too).
- **Headlines.** "Found your / Steam library" and "Found your installed / Steam games" are one catalogue key each
  with a line break where the lit line starts (`"Found your\nSteam library"`); `steam_library_copy` splits it into
  `found_top` and `found_lit`. Each language puts the break where its own words split (Turkish puts the noun first and
  "bulundu" on the lit line), and no half is a generic fragment another screen could borrow. German and Hungarian
  say "Steam games" on the lit line ("Gefunden: deine / Steam-Spiele", "Megvannak a / Steam-játékaid"):
  "Steam-Bibliothek" and "Steam-könyvtárad" are wider than the 560px column at 56px and broke into three lines at
  1440px (measured with the real fonts). Font size is never changed for a language.
- **Fixture.** `?firstrun=usual&firstrunstep=11&steamlib=found|several|no_account|nothing|installed_only|keyed|private|key_refused`
  (`fixtures/steam_library/*.json`, hand-written data); `&steamfolder=ok` makes Choose the Steam folder find one.

**Shared tag.** A game whose `family_shared` is set (only with a key whose owned list leaves it out, see above) gets a
"Shared" text pill with the tooltip "Shared with you by family on Steam" (`SharedTag.tsx`). It uses no colour of its
own, only a neutral tint: the queue pill's shape with a 10% text tint, so it never competes with the status colours. Desktop puts it in the tile's flag row; the phone grid hides that
row, so the phone shows it as a chip on the cover's top-start corner (the phone glyph sits top-end); the TV shelves
draw the same chip (tested in `SharedTag.test.tsx`). The list view (`ListRow.tsx`) has no Shared tag: the approved
design shows it on tiles, covers and the card only, so the row is unchanged. The game card shows Rust's `shared_tag` and `shared_line` under the copies line. Dev fixture:
`?shared=1` (four Steam games shared) and `&cardScene=balatro-shared`.

## Heroic as a fallback library (`moth-core/src/installed/heroic.rs`, `src/heroic_library.rs`, 2026-12-06)

Heroic keeps full GOG and Epic libraries of its signed-in accounts as JSON caches. While Moth has no
sign-in for that store, `library_update` takes the list from there (`heroic_fallback`): `store_cache/gog_library.json`
(`games`) and `legendary_library.json` (`library`) for rows, `store/timestamp.json` `totalPlayed` for minutes
(larger wins across Heroic places, first name wins). Once the store is connected the sign-in's list takes over.
A bad or empty Heroic file never wipes saved rows (`believe_answer`). Token files are never opened:
`gog_store/auth.json`, `legendaryConfig/legendary/user.json`, `entitlements.json`, Heroic's `config.json`,
`Cookies` and `Local Storage`. Tests turn the read off with `SyncEnv.read_this_pc = false` so a developer's
real Heroic cache never reaches an assertion.

## Installed games (Phase 12c part 1, `moth-core/src/installed/`, `src/installed_{scan,store,run}.rs`, `src/manual_game.rs`)

Moth finds the games that are installed on this computer from each launcher's own install records and
stores one row per game in `installed_games`. Part 2 (below) puts them first; the data is exposed as `views::GameCard.installed: bool` and `installed_source: Option<String>`.

**What a scan may take back (2026-10-17).** A source removes its own installs only when it was read whole
(`Scan::removable`). Steam's `libraryfolders.vdf` must be present, under the size cap and hold a `libraryfolders`
section; when it is not, only installs under the Steam folders actually read (`Scan.confined`) are judged and the
other libraries keep theirs. For every source, an install whose folder is gone *and* whose parent folder is also
gone (an unplugged drive, an unmounted share; `installed_store::root_is_present`) is kept: a row is removed only
when the place it lived in still exists and the folder does not. A game whose whole parent chain was deleted by
hand therefore stays listed until its folder or the row is dealt with; that is the cost of never emptying the
list because a drive is away.

Adopting a wishlisted game with a program or folder is one undo step that also puts back the program, folder and
installed mark the add attached (`UndoEntry::GameLocation`, field by field and only where the value is still the one
the add wrote), so undo never leaves a game both installed and wishlisted.

**Why it is shaped like this.**
- *Parsers are pure and live in `moth-core`.* Every launcher's file format (Valve VDF/ACF, Epic `.item`
  JSON, the GOG registry text, itch.io's cave rows, Xbox `MicrosoftGame.config`) is a function from text or
  plain rows to `Found`, tested with synthetic samples including broken and truncated files. The impure
  `installed_scan.rs` only reads files and hands the text over. The Windows registry is read through
  `reg query` (a `Registry` trait, `RegExe` on Windows only) so its output parser is testable on any OS and
  there is no `unsafe` or registry crate.
- *Default locations are data too* (`installed::locations`): the OS, home folder and a few variables are
  passed in, so Linux (incl. Flatpak Steam/Heroic/Lutris/itch), Windows and macOS paths are all unit-tested
  on Linux. Steam roots on Linux: `~/.steam/steam`, `~/.local/share/Steam`, `$XDG_DATA_HOME/Steam`, Flatpak
  Steam's `~/.var/app/com.valvesoftware.Steam/.local/share/Steam` and Canonical's Snap Steam's
  `~/snap/steam/common/.local/share/Steam` (2026-11-24; a symlinked root is read once). A location that does not exist is skipped (logged once, at debug).
- *Matching* (`installed::matcher`): the store's own id first (`Store::appid(id)`; Epic offers two ids),
  then a normalised name (letters and digits only, no trademark marks, no bracketed notes, no leading
  "the"). A name shared by several copies prefers the installing store's copy; a folder (no store) marks
  every copy. A game seen by two sources keeps the first, in `Source` order. Installs that match nothing are
  returned in the summary and not stored.
- *Read-only.* Launcher files are opened read-only and size-capped (4 MB); directory listings never follow
  symlinks out of a game folder; itch's `butler.db` is opened `mode=ro&immutable=1` so SQLite cannot create a
  `-shm`/journal beside it (cost: an itch install made while itch is open may show up after itch checkpoints).
  A test locks a launcher tree read-only and compares file metadata before and after a scan.
- *A half-written Xbox config (2026-11-25).* An Xbox folder is named by `Content/MicrosoftGame.config` or
  `appxmanifest.xml` when one gives a title, else by the folder. A config that is there, gives no title yet
  and is empty or stops before its root element closes (`installed::xbox::cut_off`: the Xbox app rewriting
  it) makes that folder unknown for the scan: nothing is added for it and the Xbox source counts as read in
  part, so no Xbox install is taken back (the folder's name could miss a game whose title differs, or name
  another one). A whole config without a usable title (only `ms-resource:` names) and text that cannot be
  followed as XML (another encoding) still give the folder's name at every scan, as before. The last title
  read is not kept, so a config that stays cut off holds back Xbox take-backs until it reads whole.
- *Storage.* `installed_games(appid PK, source, path, detected_at, last_seen)` and `game_folders(path PK,
  added_at)` are tables in `db.rs`'s additive list, not `settings_values`: both are per-device facts (like
  `game_dirs`), not per-account preferences, and a table makes "remove what was not seen" one transaction.
  A scan upserts what it matched and deletes rows it did not see, except `source = 'manual'`, and deletes
  nothing when it could read no location at all (a missing home or an unplugged drive never empties the
  list). `owned_games.installed` (set by the Epic sync) is no longer read by any view: the scan covers Epic
  too. The column stays so existing databases keep working. `game_launchers` (`installed_via`) is untouched;
  `watch::sync_launchers` still writes it.
- *Game folders.* The folder is chosen in a dialog Rust opens, resolved with `canonicalize` (so `..` and
  symlinks are gone, and a link to `/etc` is judged as `/etc`), must be a readable directory, and must pass
  `folders::check_text` (absolute, no system folder, not the whole home). Each child folder is matched by
  name; a matched game with no program/folder recorded gets a `game_dirs` row so the watcher records it.
- *Scheduling* (`installed_run`): one scan at a time (`InstalledScanner` gate); automatic triggers (startup
  after 4 s, after each finished sync, every 10 minutes) are skipped within 30 s of the last start; Scan now
  and a changed folder list always run. `Wiping` is checked before and after reading. `installed-changed` is
  emitted when the list changed (always after Scan now).
- *Manual games.* `pick_game_location` opens the dialog and keeps the path in `InstalledScanner`; the page
  gets only the file name. `library_add_manual_game(name, use_location)` takes the kept path, creates the
  `local:` game, records `exe_paths` (program) or `game_dirs` (folder) and an `installed_games` row with
  source `manual`, all in one transaction. One undo token removes the game; `repo::remove_local_games` also
  forgets its install row, program and folder. A game added without a location is not marked installed (a
  boxed copy is not on this computer).

**Epic's native Linux launcher** (Phase 12d, `installed::epic::native_installations`). It keeps
`~/.local/share/com.epicgames.eglv2/installations.jsonl` (also under `$XDG_DATA_HOME`): append-only JSON Lines,
a `{"version":1,...,"entries":N}` header, then one line per state change of an installation, keyed by
`installationId`, with `itemId`, `dir`, `platform`, `complete`, `launchExecutable`. Confirmed on 2026-10-15
against a real Death Stranding install (a `complete:false` line with `pendingVersion`, then a `complete:true`
line with `version`). Rules: the scan reads this one file and nothing else in that folder (never `auth/`,
`cookies`, `device.json`, `logs/`, `settings/`); the last line per `installationId` decides; a `complete:true`
line makes the install current; a later `complete:false` line (an update) leaves it installed; an install with
no complete line is not installed; unknown fields, the header and malformed lines are skipped; input over 4 MB
or past 20,000 lines is not read. `itemId` is the catalog item id, the same id `fetch_epic_library` uses to
build `epic:<itemId>` (`fetch/epic.rs`, `format!("epic:{item_id}")` from the library `catalogItemId`), so the match
is by id; the name for name-matching is the install folder's name. The `dir` must exist, as for the `.item`
manifests. The source is reused as `Source::Epic` (a separate label would change the generated `Source`
binding and the frontend). `launchExecutable` is kept only if it is a plain file name.
*Unverified*: the removal markers (`removed`/`deleted`/`uninstalled` true, or a `state` containing
"uninstall") are guesses, since no uninstall has been recorded; whether an uninstalled game is dropped from
the file or appended; and whether the file exists in a Flatpak or other relocated data dir. Linux only: no
Windows or macOS location is added because the native launcher is Linux-only for now (those still use the
`.item` manifests). *Reaching the watcher.* `Found`/`Install` carry an optional `exe` (bare file name). A native-launcher find
with an exe makes `installed_store::feed_watcher` write `game_dirs[appid]` = install dir and, if the file
exists in it, `exe_paths[appid]` = `<dir>/<exe>`; `watch.rs` then matches the running game by exact program
name (`names_program` is a whole-component, case-insensitive match on the command line, so Proton's
`Z:\home\u\...\Game.exe`, Wine's `steam.exe /home/u/.../Game.exe` and `proton waitforexitandrun .../Game.exe`
all match, and all map to the one appid; tested). Only games Moth already knows are matched, so no row is
invented; games Moth keeps out of the Library (`game_kinds` hidden: DLC and soundtracks share the game's
folder) are skipped, and so is everything when the kinds cannot be read. Anything the person recorded for
the game is kept; a value equal to what Moth wrote for the previous scan's install (the folder, or a program
under it) follows the install when it moves. When a scan that read at least one location no longer lists an
Epic game, the folder/program Moth wrote for it is removed (a hand-set folder that equals the old install
folder goes too; harmless because the game is gone). An install whose exe was rejected or missing is not fed
(no exe, no feed); `.item` and Wine-prefix Epic installs are not fed either.

**Not verifiable without the real launchers**: itch's `butler.db` columns (`caves`, `games`,
`install_locations`), the macOS Epic and GOG paths, Epic's `CatalogItemId` versus `AppName` as the key of
a library game (both are tried), the Xbox folder layout beyond `Content\MicrosoftGame.config`, and
`reg query` output on a non-English Windows. Each fails closed (no rows).

#*Steam installs reach the watcher too (2026-10-18).* A Steam game launched from Steam itself (not from Moth) was never
noticed, because only folder-found and native-Epic installs got a `game_dirs` row. `feed_watcher` now writes the Steam
install folder (`steamapps/common/<Game>`, which Proton's command line contains) unless an exe is recorded or the person
set another folder; a folder Moth wrote follows the install and is removed when the game is uninstalled.

## Installed games first (Phase 12c part 2)

How the data above changes what the person sees. All ranking is pure, in `moth-core`; `library.rs` and
`tonight.rs` only hand over `installed` and the source's display name.

- *Library order.* `library_view::lifted_by_pull`: installed games first, then today's pull order, then name
  (a stable partition, so each group keeps its own order). "Suggested first" uses it, so the lift is
  automatic, and "Installed first" is its own key, kept separate
  so either can change without the other. They differ now: "Installed first" (`ranks.installed`) is
  installed games A to Z (case-insensitive, appid breaks ties), then the rest A to Z, ignoring pull. The saved sort is still `suggested` (or
  nothing), so no existing preference changes, only what "Suggested first" means. A group of copies is
  installed when any copy is.
- *"Installed" is an overlay, not a status.* The band's split bar and the seven stat buttons are still a
  partition of statuses (Up next overlaps Playing, as before); the installed count is a separate
  `LibraryView.installed` stat drawn as its own chip, and `installed` is a `filter_keys` entry (visible,
  non-wishlist games only, like the other filters) with a facet in the Status group. Hidden, wishlist and
  not-game entries are never counted.
- *Tonight.* `tonight::INSTALLED_BOOST = 6.0` points. Pick scores run about 44 to 110; rule gaps are larger
  than 10, a slot-fit is worth up to 10 and the front of Up next 8. 6 is under all of them: games within 6
  points are settled in favour of what can start now, a clearly better pick still wins. Not-installed picks
  end their reason with "Not installed." (`PickView.not_installed`: the pick card has no Play button, and on the pad its cover takes the focus stop) and Up next shows a quiet "Not installed" chip. Dailies get neither
  (a check-in often happens on a phone) and neither does the plan: it is computed from Up next alone.
- *Unknown is not "not installed".* `TonightGame.installed` is an `Option`: `src-tauri/tonight.rs` sets it only
  once the scan has found at least one install (`installs_known`). A person whose scan has found nothing yet
  would otherwise see "Not installed" on every game and the toast note on every add. The same rule gates the
  Up next toast (`library::up_next_toast`, `tonight::queue_add_toast`); bulk "Add to Up next" and "Move to
  the front" keep their plain toasts. Play is unchanged for a game that is not installed.
- *The card* shows "Installed · Steam · Hades" (the install folder's own name, never the path, from
  `folders::label`) or "Not installed" (`DetailsTab.install_line`; none for wishlist games).
- *Settings count.* "N found" skips games Moth keeps out of the Library (`installed_run::game_installs`), so
  it agrees with the Library's Installed filter, except that it counts installs and the Library counts games
  (Hades from two stores is two installs, one game).
- *Refresh.* Library and Tonight reload on `installed-changed` (`api.onInstalledChanged`).

### Installed games in the reader's language (2026-12-05)

`moth_core::installed::{copy, launchers}` take the reader's `Lang` for every label, status, toast and refusal
(the scan summary is built per answer and never stored). Folder and program refusals keep their English as the
catalogue key (`Problem::message`, `ProgramProblem::message`) so callers can still tell them apart, and
`message_in(lang)` is what reaches the page.

## Games and not-games (`moth-core/src/game_kind.rs`, `src/game_kinds.rs`)

**Why.** A store library lists things that are not games (Epic's `Death Stranding Content` and `DEATH
STRANDING DIGITAL SOUNDTRACK`, `HD Wallpaper`, `Unreal Engine`, Steam's `Wallpaper Engine`). They inflated the
Library total, Tonight's picks, Up next and Year. Every owned entry now has a kind: `game | dlc | soundtrack |
tool | engine | media | demo | other_nongame`. Everything but `game` and `demo` is *not a game*: left out of the
Library tiles, band, search, store facets and header, of Tonight, Up next, Log a session and the swap list, of
Year/Rewind (games and sessions) and of the store game counts (Settings, onboarding, sync summary). Nothing is
deleted: the `owned_games` row and any sessions stay. Playable playtests and betas are `game`. A demo is
visible and labelled.

**Schema (additive, `schema_v20.rs`).** `game_kinds(appid PK, kind, reason, source, confidence, parent, meta,
decided_at, announced)` holds the classifier's verdict and the store metadata it was made from (`meta` is the
`StoreMeta` JSON: Steam `type`, Epic category paths and base-game title, GOG/itch type). `prefs_kind_choice(uuid,
appid, choice)` holds the person's call as `Prefs.kind_choice`. Two tables, not a column on `owned_games`,
because `replace_owned_games` rewrites a store's rows on every sync and would drop a column's value, and
because the person's call must not live where a sync can touch it. Their call being a pref means it already
has undo (`UndoEntry::Prefs`), backup merge ("Game or not") and Delete-all for free, and it **always wins**:
`game_kind::effective` applies it after the classifier, and re-classifying never writes the table it lives in.
An entry with no row (hand-added `local:` games, unclassified) is a game.

**Per game, not per copy.** A game with several store copies is one group, and it counts as a game unless
*every* copy is a not-game (`game_kind::group_has_visible_copy`, fed the effective
verdicts, so the person's call is already applied). Otherwise one stray soundtrack copy, or a mis-named one,
would drop the whole game and its sessions from Year, Tonight and the counts. `World::counts_as_game`, Year,
Rewind, Library tiles/Up next and Tonight's `games_only` all go through it.

**Classifier** (pure, `moth-core`, order of precedence):
1. *Store metadata first.* Steam `appdetails.type` (`game`, `dlc`, `music` = soundtrack, `demo`,
   `video/series/episode` = media, `application/tool` = tool, `advertising/mod/hardware` = other). Kept in
   `genres.json` as `type`, backward compatible: an entry cached before has no `type` and is asked for again by
   the existing appdetails step (same limit/cancel/resume, and a failed ask waits a day via `type_tried`).
   Epic catalog `categories` (already received by the title lookup, no new call): `addons*`/`digitalextras` or a
   `mainGameItem` = DLC, `engines` = engine, `games*` = game, `editors`/`software` = tool; `applications` alone
   says nothing (many base games list only that). GOG `isGame`/`isMovie` flags, itch.io `classification`.
2. A store verdict of *not a game* is only sharpened by the name (an add-on called "... Soundtrack" is a
   soundtrack).
3. *Name rules*, whole words only, a phrase table (`soundtrack`, `OST`, `artbook`, `wallpaper`, `Wallpaper
   Engine`, `Unreal Engine` and names made of only engine words, UE versions like `4.27-Chaos`, `dedicated
   server`, `SDK`, `season pass`, `pre-order bonus`, `character/costume/skin/cosmetic/supporter pack`, `deluxe
   content`, `DLC`, `tech beta`/`tech test`/`technical test`). Single common words (`content`, `tool`, `editor`,
   `beta`, `playtest`, `costume`) are never a rule alone; tests list the false-positive guards. These run
   even when the store says "game" (Mortal Shell Tech Beta is in Epic's `games` category).
4. Steam games whose genres are all software genres (Utilities, Animation & Modeling, ...) are tools.
5. Library pass: an entry that nothing else flagged and that is an owned game's name plus add-on words
   ("Death Stranding Content") is DLC. The same prefix match gives each not-game its `parent`, which the
   parent card's Details lists as "Includes: Content, Digital Soundtrack" (and Epic's `mainGameItem` title
   is used first). The longest owned game name wins.

**When it runs.** `game_kinds::ensure` (inside `compute_games`) classifies offline the first time an owned entry
has no row: the first start after the update, or a store connected without a sync. `Run::classify` in the sync
runs `reclassify` after the library step (with the metadata that fetch brought) and again after the
appdetails step (Steam types). `announce` runs once at the end: it counts rows still `announced = 0` whose kind
is hidden and that the person did not decide, sets them to 1, and the summary notes "Hid 3 non-games". A kind
that changes resets the flag, so a Steam type arriving late is news once. `counts.games` subtracts the
hidden entries of the stores that were read.

**Not verified offline.** The exact Epic category strings of real add-ons and engines (assumed from the
catalog API's `categories[].path`), GOG's `isGame`/`isMovie` on `getFilteredProducts`, itch.io's
`classification` on `owned-keys`, and whether a Steam playtest app's `type` is `game`. Xbox sends no type that
is read, so it relies on names. Judgment calls: `Final Technical Test` entries are hidden as tech tests
(override with "This is a game"). The placement inbox (store-hours questions) is not filtered by kind in the
shell; Year's untracked rows and the Settings "to review" counts are.

**UI.** Library filters → Status → "Not games (N)" lists them, each with its reason as the badge ("Soundtrack",
"DLC", "Tool", "Engine", "Tech test") and a one-line note; the bulk bar offers "Not a game" (or "This is a
game" under that filter) as one undo step. The card's Details tab has a "Counted as" block with the same
two choices plus "Let Moth decide" once the person has chosen. API: `setGameKind(appid, "game" | "not_game" |
null)`; selections use `bulkUpdate` with `not_game` / `is_game`.

**Tests.** `moth-core/src/game_kind/tests.rs` (rule tables, false-positive guards, Epic/Steam/GOG/itch
mapping, library pass, parents, choice precedence), `src/game_kinds/tests.rs` (the real names, nothing
deleted, first start offline, the person's call wins and survives re-classifying, undo, announce-once, Library
counts, Settings/onboarding counts, Tonight/Up next, Year sessions, card block, bulk, backup),
`src/sync/kind_tests.rs` (the sync hook against a stub), `examples/kinds_smoke_test.rs` (a scratch copy, never
the real data).

## Epic library paging and the state token (Phase 12d, `fetch/epic.rs`, `epic_sync.rs`)

**Unverified.** Both halves come from Nenad's notes on Epic's native Linux launcher, not from a captured
response. The first live Sync is the check; nothing in the tests has talked to Epic.

- **Paging.** `fetch_epic_library_from` GETs `/library/api/public/items?includeMetadata=true&count=100` and,
  while `responseMetadata.nextCursor` is present and non-empty, repeats with `cursor=<value>` set through
  reqwest's `.query` (so `+ / = & space` are encoded, never concatenated). Production still uses the old
  `/items` path; Nenad's notes mention `/v2/items?...count=500`, which would be a one-line change in
  `fetch_library_ids` if `/items` turns out to ignore cursors. A first live Sync of ~200 items showing
  102 means it does.
- **All or nothing.** `replace_owned_games` deletes then re-inserts, so a partial set would delete games.
  Any failed page, a repeated cursor, or more than 50 pages fails the whole Epic fetch; the other stores
  and the stored Epic rows are untouched. Errors go through `scrub` and never contain a cursor. Ids are
  deduped across pages; titles are still looked up 40 at a time.
- **Cancel.** The sync's `Gate` is checked before each library page and each catalog batch, so Cancel or
  Delete all stops a long Epic read between calls (a stopped read fails the fetch like a failed page).
- **Pooled clients.** `fetch::http_client`, `token_client` and the Steam client are built once (`OnceLock`)
  with a 10 s connect timeout; the token client still never follows a redirect.
- **Required fields.** An Epic page must carry both `records` and `responseMetadata`; an answer missing
  either is an error, never an empty library. `library_update::believe_answer` then refuses an empty GOG or
  Epic list while rows are saved for that store (the sync fails with "<Store> sent an empty games list..."
  and the rows stay).
- **Endpoint seam.** `EpicEndpoints { library, catalog }` (`production()` is the real hosts) lets tests use
  `stub_http`. Only the library fetch and the status check use it; the art lookup keeps its own URL.
- **State token.** The first page's `responseMetadata.stateToken`, if any, is saved in the `epic_state`
  table (one row per `store_account`: token, time of the last full fetch) after the games are saved. A
  full fetch with no token clears the row. Before a full fetch, a token under 7 days old makes
  `epic_sync::read` GET `/library/api/public/stateToken/<token>/status` (token as an encoded path segment).
  The reload is skipped only if the answer is 2xx JSON with `valid`, `isValid` or `stateValid` equal to
  `true`, or a `status`/`state` string equal to `valid` or `unchanged` (any case). Every other outcome
  (error, 4xx, non-JSON, unknown shape, `false`) does the full fetch. These shapes are guesses; if the real
  answer differs the skip simply never fires, which is safe.
- **A skipped sync** returns the stored Epic rows from `owned_games` with `installed` recomputed from the
  Wine prefix, so everything downstream behaves as after a fetch (no fresh store metadata, so classification
  keeps what is stored). The last-fetch time is not advanced, so a full fetch happens at least weekly. It is
  logged as "Epic: unchanged, skipped reload." in the sync log; there is no Rust-copy field for such notes.
- **Privacy.** The token is never logged. It lives only in `moth.sqlite3`: deleted with it by Delete
  everything, left out of the safety copy (`VACUUM INTO` copy has the table emptied), not part of the JSON
  backup or exports, and cleared when Epic is disconnected.
- **First live Sync should show:** the Epic count rising past one page (about 200 for Nenad's account),
  then a second Sync within a week logging "Epic: unchanged, skipped reload." If it never does, the
  status address or answer shape differs from the guess above.

## Fetch review fixes (`fetch/`, `backup.rs`, `covers.rs`, 2026-10-17)

- **GOG achievements are protected like Steam's.** Only a parsed `items` document replaces a game's entry. A 429,
  5xx, 401 or unparsable answer changes nothing (the entry keeps its history and its old `fetched_at`, so it is
  asked again next sync). A 404 or an empty list is "none": a game with stored counts keeps them the first time
  (`none_seen: 1`, the same rule as `steam_stats::note_none`) and loses them when the next fetch agrees; a game
  never seen with achievements is settled for the day.
- **GOG library paging.** `gog_library_request` reads `getFilteredProducts` page by page. `products` (an array)
  and `totalPages` (an integer) are both required: a page missing either, or with `totalPages` of another type,
  fails the whole read instead of being taken as one page or an empty library. More than `GOG_MAX_PAGES` (100)
  pages, or a page that adds no new id (a repeated page), also stops the read with an error. `believe_answer`
  guards the empty case as for Epic.
- **GOG achievements pace and cut-offs.** One request per game with a 250 ms pause between them. The run stops
  at the first 429 or after `MAX_FAILURES_IN_A_ROW` (5) failures in a row; both log a warning and the games not
  reached are asked again next sync. The sync's failure lines do not carry this (Steam's do, via
  `steam_stats`); that needs a `sync.rs` change.
- **Appdetails backoff.** A failed lookup is remembered in `appdetails_failures.json` (`apps.<appid>.failures` and
  `retry_on`): the app is asked again after 1, 2, 4, then 7 days, and a success clears it, so a delisted app costs
  one call a week and never starves the others under the per-run limit. Requests are spaced 400 ms. A 429 ends
  the batch and writes `paused_until` (the `Retry-After` seconds, an hour by default, at most a day); later runs ask
  nothing until it passes. The file is a Delete-all file.
- **Appdetails size cap** (2026-11-24). `fetch::fetch_appdetails` (the appdetails pass and the DLC radar) refuses an
  answer over 2 MB, the cap `release_check` uses on the same endpoint (a big game's answer is a few hundred kB): a
  `Content-Length` over it is refused unread, and the body is read at most one byte past it, so an answer without a
  length is never held whole. An oversize answer is a failed lookup ("Steam's answer for <appid> is larger than
  2 MB" in the log): the backoff above applies and nothing is written to `genres.json` or `release_dates.json`.
- **Store art goes through `art_net`.** `download_store_art` sends every Steam and Epic image request through the
  `Fetcher` (allow-list in `moth_core::art_hosts`, now including Epic's catalog CDN hosts; content type; 4 MiB cap),
  checks magic bytes and shape with `accept_download`, and writes through `write_atomic`, so an error page or a
  half-written file never becomes art. The tall image is saved as the store `cover`, never `portrait`
  (`portrait` is what `ArtIndex` treats as the person's own picture, and `prune_shadowed` deletes the lower kinds
  beside it). Something with nothing usable leaves a `.miss` marker and is asked again after 30 days. An existing
  cover or portrait that is not a picture (wrong first bytes or size) is removed and fetched again; empty files
  from older versions still count as "nothing there". `art_net::Reply` tells a real 404/410 (`NotFound`) from an
  answer that was not usable (`Unusable`: a sign-in page or other wrong type, too large, 403, an address off the
  list). Steam cover art writes the empty marker only for `NotFound`; an unusable answer writes a dated `.miss` file;
  both are asked again after 30 days (the empty marker by its mtime), and a captive-portal page is never settled
  for good. One `ArtIndex` scan serves a whole pass, not one per game.
- **Epic names.** A failed catalog title batch no longer stops the reload (ownership, installed flags and play
  time still apply). `fetch_epic_library_keeping` takes the stored names: an id whose batch failed, or that the
  catalog did not name, keeps its stored name, and only a never-seen id is called `Epic <id>`. The failed batch's
  ids come back in `EpicFetch.unconfirmed`; their store metadata is not overwritten, and the state token is cleared
  so the next sync reads the library in full instead of skipping it.
- **Epic install drive.** `wine_install_dir` reads the drive letter in either case; `C:` is `drive_c`, any other
  letter follows the prefix's `dosdevices/<letter>:` link, and an unmapped letter or a `..` means "not found".
- **VDF escapes are decoded** (`\\` `\"` `\n` `\t`), so a UNC library path in `libraryfolders.vdf` is read as written.
- **Restore reports.** Only `local:` games are created from a backup. Sessions for a store game Moth does not have
  yet are restored as sessions, and the report says "N sessions for M games are waiting for Steam"; the game comes
  from that store's own sync. A setting the app rejects is listed in the report instead of being dropped silently.
- **Unreadable rows.** `covers::art_games`/`known_appids` count rows that fail to read, log the count only, and the
  Settings art report says "N games could not be read".
- **Arrival answers** take the write lock first (`db::write`): a deferred transaction that read
  before another connection's commit failed with a snapshot error that `busy_timeout` does not cover.
- **Smoke scratch copies** snapshot the database with `VACUUM INTO` from a read-only connection instead of copying
  `moth.sqlite3`, `-wal` and `-shm` as separate files.
- **Removing the profile picture** keeps the old bytes in the undo entry, and a failed view puts the picture back
  and drops the entry.

### Phase 16 follow-ups (steps 2-4)

- `repo::current_shown_buckets` (Steam, or the `cloud` bucket while no Steam ID is linked, then the key-connected and experimental buckets) is the one answer to "whose games does the person see". The import's known-games lookup, Rewind, arrivals, the year view and the views all use it, and placement takes its store-hours histories from `shown_buckets` (Steam, GOG/Epic as "GOG and Epic", itch.io, Xbox; the experimental connectors stay out of placement). Sync write sites keep choosing their own bucket.
- `library_commands::respond` hands out the undo token with `undo::push_then_build` before it loads the world, so a load failure takes the committed change back ("Nothing was changed") instead of leaving it without an undo.
- `StatsRun.verified` is true when this sync's Steam owned-games call already worked (`update.fetched` holds Steam). A bare 401/403 settles as that game being private only once the key is verified, by the sync or by Steam answering a game in the pass; before that, refusals are held, three end the pass with "Steam rejected this key", and games still held at the end stay unwritten.

## Achievements data protection (`steam_stats.rs`, 2026-10-17)

`classify_player` believes only a Steam achievements document: a 200 or the 400/404 Steam gives a game
without stats, each with a `playerstats` object, and no achievements is "none". A page that isn't JSON, a
body without `playerstats`, a 5xx or any other status is `Failed`: the stored entry stays and its
`fetched_at` stays old, so the game is asked again. A "none" answer for a game with stored achievements
only marks the entry (`none_seen: 1`); the next fetch that agrees replaces it, and a good answer
(`entry_with`) clears the mark. An empty global-percentages answer counts as a failure and leaves
`percent_fetched_at` old; a partial one changes only the achievements it names.

A 401/403 is a private profile only when it comes with that `playerstats` document (Steam sends one saying
"Profile is not public"). Steam also answers 403 with a plain "Forbidden" page for an invalid or revoked
API key, and that has no `playerstats` (`Player::Refused`). When the first answers of a pass are such
refusals (`KEY_REFUSALS`, 3, before any game has answered), the pass ends with "Steam rejected this key.
Check it was copied whole." (`StatsOutcome.aborted`, which `sync.rs` turns into the Steam failure line),
marks no game private and writes nothing. Those refusals are only held meanwhile: when an answer comes in,
the held games become private, and after any answer a bare refusal is simply one private game. If the pass ends
with games still held and nothing ever answered (one or two candidates, or refusals followed by network
failures), they stay unwritten, are asked again next pass, and the pass reports the same "Steam rejected this
key" line once (`reject_held`).

## GOG and Epic play time (`store_playtime.rs`, `moth-core/src/store_playtime.rs`)

**Settle rules (2026-10-17).** `settle` writes a reported game's minutes (even if lower: the store corrected
them) and keeps the previous minutes of every game the answer lacks: an empty answer, a partial one and a
per-game 404 are "no information". A failed call keeps all. A kept game is listed in that day's snapshot as unmeasured, so the planner never reads a step down to 0 and back up. The log line counts games kept and lowered.

**Clamps (2026-10-17).** Every total is checked before it is converted or added: Epic's seconds must be
`0..=MAX_LIFETIME_MINUTES * 60` and GOG's minutes `0..=MAX_LIFETIME_MINUTES` (the PSN/Xbox bound, 6,000,000
minutes). An `i64::MAX` or a millisecond-looking value is dropped like any other bad row, so `settle` keeps
that title's previous minutes, and the log line counts it under "dropped" (never the value). The sums of a
report and of a library update saturate instead of wrapping.

**Unverified against real tokens.** The endpoints and shapes come from public open-source launchers; the
first live Sync is the check (see the end of this section).

- **Why this exists.** Epic has no public playtime API, but its launcher's own library service answers one
  for the signed-in account, and GOG's Galaxy gameplay service keeps lifetime minutes for sessions the
  Galaxy client saw. Both are what launchers like Heroic and Playnite read. Moth's tokens are the same
  kind (GOG's Galaxy token, Epic's account token), so the call is tried; if a store refuses, the library
  fetch is unaffected.
- **Epic.** `GET <library host>/library/api/public/playtime/account/<account_id>/all` with the bearer
  token. `account_id` is a field of the token response `epic_auth.json` already holds whole (login and
  refresh both save the payload), so nothing new is stored. The answer is a bare array
  `{accountId, artifactId, totalTime}` with `totalTime` in whole seconds, no paging. `artifactId` is the
  library record's `appName`, not `catalogItemId`, so the library records now also keep `appName`
  (`EpicFetch.app_names`, appName to catalogItemId). Rows with no matching library record (Fortnite, engine
  tooling), another `accountId`, or a total that is negative or not a whole number are dropped. Several
  appNames for one item keep the longest and are counted as duplicates. When the state-token check skipped
  the full reload, the library pages are read again (no catalog lookups) just for the names.
  The host is `EpicEndpoints.library`, the same seam the library fetch uses.
- **GOG.** `GET <gameplay host>/users/<user_id>/sessions` returns `{total_sum, game_time: [{game_id,
  time_sum}]}` for games with time only; `time_sum` is taken as **minutes** (about 85% sure; the sync log
  line says "GOG unit assumed minutes" so it can be checked against Galaxy). `game_id` must be plain digits
  and in the library. A 404 on the bulk call falls back to
  `/games/<id>/users/<user_id>/sessions` per game (`{time_sum}`), paced (`GogEndpoints.pace`), only for up
  to 300 games, and any 401/403 ends it as a failure. The host is `GogEndpoints.gameplay`.
- **Same machinery as Steam.** The minutes land in `OwnedGame.playtime_minutes`, so `owned_games`, the
  snapshots, `views::group_played_hours` (`data_io::played_hours`), the Library hours, Year's lifetime and
  "All time" pre-Moth hours (lifetime minus recorded) need no special case. Epic seconds are rounded to
  minutes.
- **Double counting.** Steam's rule is unchanged and now covers these stores: when a store reports minutes
  for a game, that total is the lifetime and recorded sessions and imported hours are not added to it
  (`played_hours`: `store_minutes > 0` wins). The "reports playtime" signal is therefore the data: a game
  has store minutes only after a successful fetch, and a store that answered nothing leaves 0, which keeps
  the old sessions-plus-imported behaviour. `Store::facts().reports_lifetime_playtime` is now true for GOG
  and Epic, which switches on the gap offers (hours the store saw between two snapshots that Moth did not
  record become Year's untracked rows, `store_deltas`).
  Known limit, same as Steam: time played outside the launcher (Proton, a bare exe) that the store never
  saw is covered by the store total only if the store total is larger; a game with store minutes and extra
  Moth-only sessions shows the store total.
- **Baseline.** Snapshots taken before this existed hold 0 for every GOG/Epic game, which is "not asked
  yet", not "never played". `find_gaps` therefore skips a GOG/Epic game whose previous snapshot minutes are
  0 (`stores::zero_means_unasked`), so the first total is a baseline and not 100 hours of untracked play.
  The cost: a first-ever play after the game was added at 0 produces no untracked row for that interval.
- **Failure keeps the last answer.** If the call fails (401, 403, bad body, no account id, network), the
  games keep the minutes from the last good sync (`settle` in `src-tauri/src/store_playtime.rs` copies them from the previous rows; 0 if there never was one), so lifetime
  hours do not drop and no false delta appears in the next snapshot. Cancel/wipe stop the per-game fallback.
- **The store-hours check stays Steam and Xbox only** (`recon::is_checked`): Moth's own total starts from
  each game's first measured listing, and GOG/Epic listings carry no play time for a game that was never read, so every played game would be a false mismatch.
- **Log.** Each sync appends one line per store to `logs/sync.log` (128 KiB cap): rows received, mapped,
  dropped, duplicates, total hours, or "no baseline (<short reason>)". Counts only, never ids, tokens or
  bodies; errors come from `scrub`. There is no Settings status line for it yet.
- **First live Sync should show:** a `gog playtime:` and `epic playtime:` line in `logs/sync.log`. Check
  GOG's total hours against Galaxy (if it is 60 times too small or large, the unit is wrong), Epic's
  mapped count against the number of played games, and a second Sync the same day showing no new
  untracked rows. A `no baseline (HTTP 401/403)` line means the token lacks the scope for that service.

## Security review fixes (M1-M3, L1-L8, L10)

Rationale for the hardening that followed the Opus review of the login window, installed games and
cover code. The tests named here are the specification.

- **Login hosts (M1, `login_window.rs`).** A suffix like `googleapis.com`, `gstatic.com` or
  `facebook.com` also serves pages anyone can publish (a Cloud Storage bucket, a Google Site, an
  Apps Script), and that page would run inside the window that later receives the store's code.
  Only Google's own `google.com` and `recaptcha.net` still match with subdomains, minus the
  `USER_CONTENT` list (`sites`/`script`/`docs`/`drive`/`translate.google.com`, `storage` and
  `firebasestorage.googleapis.com`, `googleusercontent.com`, `appspot.com`, `web.app`,
  `firebaseapp.com`, `run.app`, `cloudfunctions.net`), which is refused first. Google APIs, gstatic,
  Facebook, Steam, Microsoft and all GOG hosts are listed host by host (GOG's `forum.gog.com` holds
  user posts). Not verifiable offline: whether a sign-in through some rarely used Google/Facebook
  host (for example `myaccount.google.com` is covered; a country domain such as `google.de` is not)
  needs a host this list lacks; the login log shows the blocked host.
- **Code tied to the session (M2).** Epic: each window gets a random 244-bit hex nonce
  (two `Uuid::new_v4`, i.e. the OS random source); the injected script navigates to
  `https://moth.invalid/epic-code/<nonce>?code=...` and `extract_epic_code` compares the path's
  nonce in constant time, so another page cannot forge the hand-off. GOG: its auth endpoint has a
  fixed `redirect_uri` and Moth cannot verify that GOG echoes a `state` parameter without calling
  it, so none is added; instead the code is taken only from the login window itself (never a
  popup, and a `window.open` to the hand-off address is refused) and only when the last
  navigation that window was allowed to make was to `login.gog.com` or `auth.gog.com`
  (`NavContext`, tracked per session). A hand-off that fails these rules is `Block`ed silently so
  a stray page cannot end the sign-in.
- **Manual locations (M3, L3).** `check_location` resolves a folder through
  `installed_scan::check_folder` (which drops the Windows `\\?\` prefix; `check_resolved_text` is
  the pure part, tested with `C:\`, `C:\Windows`, `\\?\C:\Windows` and the home folder). A program
  is canonicalised, must be a file and goes through `installed/programs.rs`: shells and system
  tools (`sh`, `bash`, `cmd.exe`, `powershell.exe`, `explorer.exe`, ...), system folders
  (`/usr/bin`, `/bin`, `C:\Windows\...`), names under 4 characters and generic ones (`game.exe`,
  `launcher.exe`, ...) are refused with a sentence. The watcher matches a program's file name only
  on a path-component boundary (`names_program`), so `Launcher.exe` no longer matches
  `EpicGamesLauncher.exe`.
- **Read-only databases (L1).** Lutris's `pga.db` opens through `sqlite_uri` (`mode=ro&immutable=1`),
  like itch, so no `-wal`/`-shm` appears in Lutris's folder.
- **Wipe flag (L2).** `scan_unless_wiping` checks before the database is opened; cover changes
  (`checked_key`), `add_game_folder`, `remove_game_folder`, `library_add_manual_game` and
  `library_hide` refuse while Moth is deleting its data.
- **Part files (L4).** `clear_parts` removes `.part` files only when 5 minutes old, so a download
  in progress is not deleted by a second fill.
- **`art://` (L5).** `art_cors::allowed_origin` echoes the request's `Origin` only for the app's own
  origins (and the Vite dev server in debug builds); other origins get no CORS header, so a remote
  login page cannot read cover images. Responses carry `X-Content-Type-Options: nosniff` and
  `Vary: Origin`. The share canvas loads covers with `crossOrigin="anonymous"` from the app origin.
- **Lookup switch (L6).** `lookup_allowed` fails closed when the setting cannot be read. "Choose
  from search" is an explicit action and sends the game's name, or the words typed instead, whatever the switch says; its dialog
  copy says "Only these words were sent." The SteamGridDB tab
  (`search_sgdb_cover_options`, only with a saved key) has its own try slots (`{key}_sgdbtry{n}`) and uses `choose_cover` with `source`;
  its copy says only these words and the key went to steamgriddb.com.
- **Slugs (L7).** A name with a non-ASCII letter gets `-<8 hex of FNV-1a(lowercase name)>` after its
  ASCII part, so two CJK names are two games; ASCII names keep their plain slug.
- **Scan (L8).** `read_capped` checks `metadata().is_file()` before opening, so a FIFO or device (or
  a link to one) cannot block the scan. Not done: a watchdog around the whole scan.
- **Covers for known games (L10).** `ensure_known` requires the appid to exist (owned, hand-added,
  played or wishlisted) before any cover command writes a file.
- Deferred: L9, L11, and M4.

## One Moth at a time (newest wins) (`src/single_instance.rs`)

Two Moths on one data folder would run two watchers and write the same SQLite file, so there is one
Moth per data folder (the dev app on `.dev-app` and the installed app do not meet). The rule is the
reverse of the usual one: the **newer** Moth stays and the older one quits.

- **Lock.** `claim` runs in `manage_state` right after `resolve_app_dirs` and before the watcher,
  SQLite, the installed scan or the cover fill start. It takes an advisory lock
  (`std::fs::File::try_lock`, stable since Rust 1.89, hence `rust-version = "1.89"`) on
  `instance.lock` in the data folder, held for the process lifetime and released by the OS if the
  process dies, so a crashed Moth never leaves a stale lock. The holder writes its pid to
  `instance.pid`, a separate file because on Windows a locked file cannot be read by another
  handle. The handle is opened by Rust's std, which is not inherited by launched games.
- **Takeover.** If the lock is held, the new Moth writes `instance.takeover` (`<pid> <unix seconds>`,
  nothing else) and polls the lock every 100 ms for 15 s. The running Moth has a thread that checks
  for that file every 300 ms (one `exists` call per tick, no process scan while idle). A request
  counts only if it is from a different pid, under a minute old and from a living process; anything
  else is deleted and ignored. On a request the thread calls `app.exit(0)`, the same path as the
  tray's Quit: `RunEvent::Exit` runs `stop_and_join_within(3 s)` (the watcher ends the live
  session as on any exit), then `single_instance::release` drops the lock. Only then does the new
  Moth start. The window and tray icon vanish because the old process ends.
- **No watch on Android** (Nenad, 2026-11-24). Android keeps one process per app, so no second Moth
  can write a request there; `claim` still takes the lock but starts the 300 ms watch only when
  `WATCHES_FOR_TAKEOVER` (`watches_for_takeover(cfg!(target_os = "android"))`) is true. That saves
  about 3.3 wakeups a second while Moth is open on a phone. The decision is a `const fn` of the
  platform so a desktop test covers both answers; the Android build itself is not compiled on a
  host without the NDK, and the change there is one `if` around the spawn.
- **A Moth that never lets go.** After the timeout the new Moth reads the holder pid from
  `instance.pid` and ends it only if that process's executable file name equals the current
  executable's (`pid_is_this_app`, with a trailing ` (deleted)` ignored for an updated binary). An
  unknown pid, an unreadable exe or a different program is never touched. If nothing is verified or
  the lock is still held after the kill, the new Moth shows a dialog and exits, removing only its
  own request file. It never runs in parallel and never deletes data. The dialog is in the saved
  language, read straight from `moth.sqlite3` (read-only) before anything else opens it; English when
  the file can't be read.
- **Races.** Two new Moths at once: the winner keeps the other's request file (it clears the file
  only if it is its own or stale), so the later one then takes over from the winner.
- **Backups, exports, wipe.** Bundles are built from the database and settings, never by copying the
  folder, so the three runtime files (`single_instance::RUNTIME_FILES`) are not in them. The wipe
  skips them silently (they are not "left alone" entries) and does not need to delete them: on
  Unix an open lock file can be removed anyway, on Windows it could not, and the running Moth
  holds it, so it is simply kept. `delete_all` + restart works: the old process exits (lock
  released) while the new one waits for it.
- **Not run** by `examples/*` smoke tests or `cargo test`; `MOTH_SMOKE_DATA_DIR` scratch folders
  would get their own lock anyway. The legacy-data copy in `resolve_app_dirs` happens before the
  lock (the lock lives in the folder it creates) and only runs into an empty folder.
- **Setup failure.** The error dialog is non-blocking (setup runs on the main thread the dialog
  needs); closing it calls `process::exit(1)`, and nothing else (state, tray) was started.

## Problem reports (Phase 12e)

A Rust panic is written to `problems.json` by the hook as it happens, but the person only sees it at the next
start (the offer is built from the run marker then); a panic that cannot take the write lock goes to
`panic-pending.jsonl` and is folded in at the next start.

`problems.rs` is the impure half; the rules (grouping, scrubbing, the crash verdict, the report text and
the GitHub links) are `moth_core::problem_report`. Everything lives in `logs/` next to `watcher.log`:

| File | What | Kept |
|---|---|---|
| `problems.json` | panics (hook on every thread), unclean exits, watcher restarts, failed store syncs, frontend errors (window errors, unhandled rejections, `ScreenBoundary`) grouped by signature with a count | 50 kinds |
| `run.json` | the run marker: start time, version, boot time, and a `last_alive` heartbeat rewritten every minute by the `run-heartbeat` thread; removed on a clean exit. A marker from before a restart is not a crash; one from the same boot is recorded as "did not close properly, last alive T", so a vanished run says when it stopped | one |
| `native.log` | Linux release builds only: the process's own error output (GTK, WebKit, Wayland messages that end an app without a panic), written from `native_log::capture` at startup. Not scrubbed, so it stays on the device and is never put in a report | this run and `native.log.1` (the run before) |

- **Crash or not.** A marker left behind in the same boot (boot time within 120 s) is a crash; one from
  before a restart is "stopped with the computer" and says nothing. SIGTERM, SIGHUP and SIGINT go
  through GLib's main-loop signal source to `app.exit(0)`, so logout, shutdown and `kill` are clean
  exits (which also ends the live session properly). Debug builds record but never show the offer.
- **Scrubbing** runs when a problem is stored (home folder only, no DB at panic time) and again over
  the whole report (game names and app ids from the library, account name, store ids, e-mail
  addresses, tokens, URL query strings, paths outside Moth's own folders).
- **Nothing is sent without a press.** The old Report a bug dialog (issue form, Copy, Save as file) is gone:
  every report goes through the one Send a report dialog (see "Error catalog and reports"). Open a GitHub
  issue still opens `issues/new?template=bug_report.yml`, now with the scrubbed summary only; the forms are
  `.github/ISSUE_TEMPLATE/*.yml` and their field ids must match `moth_core::problem_report::bug_url`.
- `offer_crash_reports` (Privacy, on by default) replaces `share_anonymous_usage`, which
  `schema_v20::OBSOLETE_TOGGLES` now drops.

## Error catalog and reports (A76, A77a)

- `moth_core::error_catalog` is the one list of problems Moth can explain: a title, a plain cause, fixes the
  code can actually detect, and an optional action (`retry`, `open_sync_settings`, `choose_folder`,
  `reconnect`, `send_report`). `ProblemRecord.catalog` holds the kind, so the problems list and the
  "Sync is paused" banner (`needs_repair::is_set` through `get_repair_banner`) show catalog wording.
  `problems::record_catalog` is for sites that know the kind; `record_known` and `record_classified`
  map error text to a kind by phrase and record only what matches. Converted: the unreadable chunk and
  repair sites in `device_sync/` and `needs_repair.rs`, the device-sync loop, store sync (`sync.rs`)
  and `routines.rs`. Not converted: `LanDeviceUnreachable` is defined but not wired (a peer being off is
  routine and would be noise); "clock ahead" has no detection in the code, so it has no kind.
- `moth_core::report_bundle` builds the report (Worker schema v1: `schema_version`, `kind`,
  `app_version`, `os`, `step`, `summary`, plus `log_tail`, `state`, `sync_trace`, optional `note`). The
  state holds counts, transports, a key fingerprint and pseudonymised event-log heads, never names,
  paths, tokens or the key. `report_gather.rs` collects the inputs; `report_seam.rs` is the only place
  that POSTs (`ENDPOINT`), mapping 201 (with or without an issue number), 413, 415, 422, 429 and offline to
  `SendOutcome`. Open GitHub issue carries the scrubbed summary only.
- `auto_report.rs`: the `auto_reports` switch is off by default and device-only (`set_events::DEVICE_ONLY`,
  `backup::DEVICE_SETTINGS`). It sends only after the one-time confirmation (`confirmed` in
  `logs/auto_report.json`), at most one report per fingerprint per day, with a one-hour retry throttle;
  triggers are crashes and sync problems (repair included). The sent history is the same file.
- **Phase C (v22 frames 06 and 07).**
  - One dialog: `build_report_preview` returns `moth_core::report_preview::ReportPreview` (four sections:
    Summary, Last log lines, State counts, Sync trace; `text` is the plain-text form). `problem` is a problems-list
    row id, `"crash"` (the pending crash from `problems::pending`) or nothing (manual). `save_report_to_file`
    writes that text, default name `moth-report-YYYY-MM-DD.txt`. `send_report` posts the JSON and remembers
    the report only when the answer was `Sent`; offline, too large (413), rate limited (429) and failed each carry
    their own `SendOutcome.actions` so the dialog only draws what Rust chose.
  - **Save after a failed send (2026-11-14).** Every result but `Sent` already offers Save to file
    (`error_catalog::send_outcome`; the dialog's `save_to_file` button). `send_report` now keeps the bundle that
    failed (`UNSENT`, memory only, 30 minutes, with the note and problem it was built for; a delivered send clears
    it), and `save_report_to_file` writes that same scrubbed bundle (`bundle_to_save`) instead of gathering a new
    one, so the file holds only what would have been sent: no log line written after the attempt. It is the same
    plain-text form as before, the person attaches it to an email.
  - Sent history keeps the last 20 (`report_bundle::MAX_HISTORY`), each with `copy`, the scrubbed bundle JSON that
    was sent (never the text typed before scrubbing). A row's id is `sent_at|fingerprint`;
    `get_sent_report_preview` and `save_sent_report_to_file` read the copy, so a row opens read-only with no Send.
    Entries from before copies existed load with `can_open: false`. Clear history and Delete all both remove the
    file. The logs folder sits beside the data folder (`<repo_root>/logs`, `problems::logs_dir_for`), so Delete all
    clears it separately (`delete_all::clear_logs`): every `.log`, `.json` and `.jsonl` file in it goes (sent
    reports, the `confirmed` consent flag, problems, usage, diagnostics, self-check, watcher and login logs), and the
    interrupted atomic-write leftovers (`.<name>.json.<pid>.<n>.tmp`, `json_io`) go too, and the live `moth.log` is emptied instead of deleted (the logger keeps writing to it, and later lines would land in a file being deleted; Windows could delete it, `FILE_SHARE_DELETE`). `delete_all` has tests
    for the 20-entry file and for the other logs. The `logs` entry on the data-folder allow-list covers
    `<data>/logs/games`.
  - "Fixed": `ProblemRecord.fixed_at` is set by `problems::mark_fixed` when the cause goes away (folder, Drive, LAN and
    store passes on success; Sync is paused when `needs_repair` is clear, checked in `get_problems_view`). The view
    lists a fixed row for `FIXED_STAYS_SECS` and the Help list drops it about 4 s after it first shows Fixed. A new
    occurrence clears the mark. A store login fix only marks that store's row (`detail_starts`).
  - The Deck: `View` is a hold button like `X` (press fires on release, hold at 450 ms). The repair banner owns
    `pad-view` (Send a report) and `pad-view-hold` (dismiss) only while it is showing and never takes focus.

## Desktop shell and routines (Phase 12g)

- `desktop.rs`: start at login (`~/.config/autostart/moth.desktop` or `HKCU\…\Run`, reconciled with the
  `start_at_login` switch at start, after a change and after an undo), `--hidden`, and `window.json`
  (size, position, maximized; used only when its middle is on a monitor that is still there). The main
  window is `"visible": false` in `tauri.conf.json` and shown by `show_main`.
- `routines.rs`: one thread, a check every 30 minutes from 90 s after start: `backups/moth-YYYY-MM-DD.sqlite3`
  through `VACUUM INTO` (7 kept) and the automatic sync (`auto_sync`, due after 6 hours) through
  `sync::start_background`, which shares `SyncControl` with Sync all. Both skip while Delete all runs.
- `long_session_check.rs`: the Needs-you question; answers in `session_checks (uuid, start, answer)`.
- `times_up.rs`: `tonight_budget.json` (what Tonight's chip said, when, and whether the note went out);
  the watcher calls `check` after each poll. The game is named by `repo::game_name` (Steam, GOG, Epic or by hand;
  "your game" only when unknown) and the time played since the budget is one `SUM` query, not a read of every session.
  A budget belongs to an evening (`moth_core::times_up::evening_day`: the local date, with hours before 05:00 counting
  to the evening before), so one set at 23:00 still fires at 00:30 and expires the next evening.

## Library filters: platforms and features (Phase 12h)

- `fetch/appdetails.rs` keeps two more things from Steam's appdetails in `genres.json`: `categories` (the numbers)
  and `platforms` (the keys marked true). `needs_type_fetch` asks again, once a day at most, for an
  entry missing `type`, `categories` or `platforms`, so an existing cache fills in over a few syncs.
- `bridge::read_store_details` reads them; `library.rs` unions them across a game's copies and hands
  them to `moth_core::store_details` for the labels the Library's Platform and Features sections show.
- `game_tags.rs` asks GOG's GamesDB (`/platforms/{steam|gog|epic}/external_releases/{id}`, through the
  covers' allow-listed `HttpFetcher`) for genres, themes, game modes and systems: up to 300 games per
  sync, most played first, 150 ms apart. A 404 or unreadable body is cached as `{"none": true}` and asked
  again after 30 days; a busy server ends the step without marking anything. The step runs after the
  Steam appdetails and never fails the sync. `library.rs` merges it with Steam's genres, categories and
  platforms through `moth_core::game_tags`.
- **Fallbacks (2026-11-14).** Genres: Steam's for Steam games, then the GamesDB's, then, for a game the
  GamesDB has no record of (hand-added, itch.io, consoles, or a `none` answer), the genres Lutris.net's
  search answer lists for the game the cover lookup matched (`art_sources::LutrisGame::genres`, kept by
  `covers::fetch_lutris` in `lutris_genres.json` through `game_tags::remember_lutris`; no request of its
  own, an answer without genres keeps the ones kept, Delete all removes the file). They fold through the
  same vocabulary (`moth_core::game_tags::genres`). Features: a game with no Steam answer already took its
  Features words from the GamesDB game modes (`store_details::with_modes` in `world::tags_of`, the same
  record `game_tags.rs` reads), and its Platform from the GamesDB systems; no change was needed.

## Arrivals: bought now, or had before (`moth-core/src/arrivals.rs`, `year_view/acquired.rs`, `src/arrivals.rs`)

A store's first sync is its baseline; games first seen in a later sync count as bought that day. When one sync brings in more than two undecided games of a store (a sale bundle, or Moth first seeing an older library), `pending_batches` returns them as one batch and the app asks once. "Bought now" keeps `Acquired::Added`; "Had them before" makes each `Acquired::AlreadyHad`. Answers are stored per copy in `acquisition_decisions` (`appid` primary key), so later syncs and recomputation keep them; a decision never turns a baseline game into a new one, and a game owned at a baseline on any store stays `AlreadyHad` through `combine`. "Decide later" stores nothing, so the question returns after the next sync or launch.

`answer_arrivals` takes only a batch id and a verdict; the games written are the ones Moth still asks about for that id, so no other appid can be written. Games of one store seen on the same day by two accounts are one batch. The table is a plain per-install table: Delete all removes the database file, disconnecting a store keeps snapshots and answers, and the JSON backup does not carry it (a restore asks again).

## Finished before Moth (`prefs_finished_before_moth`, `library_ops::set_finished_before_moth`)

A game finished long ago still reads as finished everywhere its status shows (Library, card, filters, Tonight exclusions, the Year status dots and library mix), but is kept out of every Year number that counts finishes. The flag is a list of appids in `Prefs` (`finished_before_moth`), stored in an additive table created by `schema_v20::NEW_TABLES` (`CREATE TABLE IF NOT EXISTS`, so older databases gain it on open and nothing existing is touched). It is keyed like `prefs_completed`, per copy, and written to every copy of a game; a flag only lives while the game is finished (save and load both drop strays, and un-finishing, Up next, Set aside, Dropped and Endless clear it). Finishing a game that is already flagged keeps the flag. Backups carry it through `Prefs`; an older backup without the field reads as no flags, and a merge brings the flag only with a finish it adds.

`year.rs` copies the flag onto `YearGame::finished_before_moth`; `Ctx::finished_in` skips flagged games, so the Finished stat, records, milestones, badges, Standing, HLTB rows, Collection flow, Rewind chapters and the share card all follow. Also left out: the Collection length groups and the Platforms finish rate (completion shares). Deliberately kept: `finished_on`, `status_of` and `YearGame::playing`, the Tonight/backlog/prediction "is it done" logic, and the status segments and covers on Games and Platforms, which describe where a game stands rather than count finishes.

## Finished with no hours (`moth-core/src/fill_hours.rs`, `src/fill_hours.rs`)

A game marked finished with 0 lifetime hours (store minutes, sessions, imported hours and any hours
fix, as `views::group_played_hours` reads them, which is what Year uses) is almost always an old game
the person played as a kid or without a store. `moth_core::fill_hours::zero_hour_finished` lists them
(not hidden, not a not-game, not dismissed); the app asks after each sync and at launch, and right
after the person marks a zero-hour game finished on its card. All the games come in one grid
(`FillHoursDialog`: cover, name and store, How Long to Beat's main story, an hours box prefilled with
that time, Skip and Never ask per row; the card's single game is the same grid with one row). The
answer is `answer_fill_hours_batch`: each entry goes through `fill` (hours as a `HoursFix::Total`, so
they are "hours from before Moth" and Year's All time counts them, and the finish flagged
finished-before-Moth), all in one undo step with one toast ("Added hours to N games." or, for one
game, its own sentence). `fill` refuses non-finite or out-of-range (0 < h <= 10000) hours, an
unfinished game and a game that has hours by now; it checks everything before it writes, so a
refused entry changes nothing. A refused entry (or a game listed twice) never blocks the others: it
comes back in `refused` with its reason and the grid keeps that row; when every entry is refused
nothing is saved and no undo is pushed. An empty batch or one over `MAX_BATCH` (2000) is refused
whole. "Never ask" is `dismiss_fill_hours`, a row in `fill_hours_dismissed` (keyed by the game's
primary copy, any copy counts). "Not now" keeps nothing: the grid returns after the next sync or
launch. The launch prompt waits behind the arrivals question rather than stacking two dialogs.

Grid behaviour worth knowing: row text lives in each row (a ref map in the dialog holds the values
so Save and a list refresh can read them), and the dialog only re-renders when the count of
valid/invalid rows changes, not per keystroke; rows use `content-visibility: auto` instead of
windowing so Fill all, Clear all and Enter-to-next-row see every row. Save is held while any row
holds text that is not hours (the row says so), so a typo is never skipped silently; empty and
skipped rows are simply left out. While a sync runs the open grid stays as it is, and when the sync
ends the fresh list is merged by game: typed values stay, new games appear, saved ones leave.

## Hide, "Remove from library" and Set aside on the card

The card has a Set aside toggle (the `aside` status; bringing it back picks Playing or Never played
by the game's hours, as the Status select does) and "Remove from library", which is the existing
`prefs.hidden` flag behind a confirmation. Nothing is deleted: a store game would come back on the
next sync if it were, and hours, sessions and the finish are worth keeping. A hidden game is listed
under the Library's Hidden filter, and its card then offers "Show in Library".

## Store wishlists (`wishlist_import.rs`, `moth-core/src/wishlist_import.rs`)

**Unverified against real tokens** (Steam's call is the solid one; GOG's and Epic's come from public
launchers and web clients). The first live Sync is the check.

- **When.** `Run::wishlists` in `sync.rs`, right after the library step and before the enrich step (so the
  Steam appdetails pass that already covers `prefs.wishlist` also gives imported games genres and release
  dates). One call set per connected store in scope; GOG and Epic use the tokens the library step just
  refreshed (`LibraryUpdate.auths`). Nothing here can fail the sync: an error becomes a `sync.log` line.
- **Steam.** `GET <api>/IWishlistService/GetWishlist/v1/?key&steamid` gives `{response:{items:[{appid,
  priority, date_added}]}}`, no names. The base follows `SteamNet.base`, so tests stay on the stub. Names come
  from `store.steampowered.com/api/appdetails?appids=<id>&filters=basic`, one call per game, paced, at most 40
  per sync; the batch `IStoreBrowseService/GetItems` was not used because its shape could not be grounded. Art
  is the Steam CDN cover the cover pipeline already fetches for any `prefs_wishlist` appid.
- **GOG.** `GET embed.gog.com/user/wishlist.json` with the bearer (no redirects followed: a bearer the host
  does not take is answered with a redirect to the login page, and so is an HTML body, both "bearer not
  accepted"). `{"wishlist":{"<productId>":true}}`; an empty list may arrive as `[]`. Titles from
  `api.gog.com/products/<id>` (public, no bearer; the same host the cover code uses). Art is GOG's CDN cover,
  which `store_art_id` already allows for `gog:` ids.
- **Epic (experimental).** `POST graphql.epicgames.com/graphql`, operation `getWishlist`, 100 per page, up to 20
  pages. The selection adds `offer(locale){title keyImages items{id namespace}}` to each element: `offerId` and
  `namespace` are not catalog item ids, so the appid is `epic:<first item id>` of the offer (a multi-item bundle
  therefore maps to its first item; the answer carries no item type to pick a base game by). An element
  without a usable item is counted as "unmatched" in the log. `sortBy` is sent as `DATE_ADDED`, a guess. Epic
  entries get their title from the answer; no Epic wishlist art is fetched (the Epic art step only covers
  owned games), so those use the Lutris lookup or the placeholder like any other unowned non-Steam game.
  Endpoints sit in `Endpoints`, beside the `EpicEndpoints` the library fetch uses.
- **Model.** `Prefs.wishlist` keeps its meaning (every wishlist entry, imported or not). Two additions,
  both migration-safe `CREATE TABLE IF NOT EXISTS` in `schema_v20.rs` and part of backups (old backups load
  with both empty): `wishlist_origin` (appid to `steam`/`gog`/`epic`, present only for entries a sync added)
  and `dismissed_wishlist_import` (imported entries the person removed). A backup restore gives a restored
  entry its origin only when the backup added the entry, and any origin without a wishlist entry is dropped.
- **Day added (`wishlist_added`, schema 25, 2026-11-28).** `Prefs.wishlist_added` (appid to `YYYY-MM-DD`, table
  `prefs_wishlist_added`, synced through the event log like `wishlist_origin`, adopted at step 25) is the day a
  game went on the wishlist. Steam's `GetWishlist` carries `date_added` as unix seconds; `parse_steam_added` turns
  it into a UTC day and `Fetched.added` carries it to `apply_plan`, which calls `moth_core::wishlist_import::stamp_added`.
  GOG and Epic give no day, so those entries get the day Moth first saw them. `stamp_added` takes `today` as an
  argument (moth-core reads no clock): an entry with no day gets the store's day, else today; a held day is
  replaced only by an earlier store day; a day that is not a date is replaced; the day of a game that left the
  wishlist is dropped (`save_prefs` also drops it, so the row and its event go). A hand-add (`add_to_wishlist_cmd`) and a
  spreadsheet or Playnite import with a Wishlist status (`apply_status`) stamp today. Rows that predate the table
  are dated once, with the day they are first seen, by `watch::chores::stamp_wishlist_days_once_a_day` (first poll
  of each local day; it also catches entries a device synced without a day) and by the next wishlist sync. A backup
  restore keeps the earlier of its day and the day already held and drops days of games that are not wished or
  not dates (`prefs_merge`); an old backup without the field loads with it empty.
- **Names live in `local_games`**, exactly where a hand-added wishlist game's name lives (`merged_owned`
  builds the card from it, the cover pipeline reads it through `art_games`). A name that could not be found is
  the placeholder (`Steam app 570`, `GOG 12`, `Epic ab..`) and is looked up again every sync until it is real.
  The row is removed with an entry the sync itself removes (unless the game has sessions); a hand removal
  leaves the row alone, as it would for any wishlist game, because "Add to Library" keeps it.
- **Rules** (`moth_core::wishlist_import::plan`, pure): add what the store lists unless it is owned or
  dismissed; a hand-added entry stays manual even when the store lists it (no origin is written); an imported
  entry is removed only when its origin is this store and a fetch **succeeded with a non-empty answer** that
  no longer lists it, or when it is now owned; a failed or empty answer removes nothing (an empty answer is also
  what a private profile gives). The hand-removal of an imported entry is detected, not hooked: an origin whose
  entry is no longer in the wishlist is moved to the dismissed set on the next sync, so no remove action had to
  change. A dismissed id is forgotten once the store stops listing it, so wishing for the game again imports
  it again. There is no screen for the dismissed set; adding the game by hand from the Library works as ever.
- **UI.** A wishlist game's card, Details tab, says "Steam wishlist" / "GOG wishlist" / "Epic wishlist".
  Library tiles and Settings store rows are unchanged (Settings has no per-step status pattern, same as play time).
- **Log.** `logs/sync.log`: `steam wishlist: N items (A new, B existing)`, the same for gog and epic (Epic adds
  `, U unmatched` when some were), or `<store> wishlist: no import (HTTP 403 | empty answer | bearer not
  accepted (...) | ...)`. Counts and short reasons only; errors come from `scrub`.
- **First live Sync should show:** a `steam wishlist:` line with your real count; `gog wishlist:` either a
  count or `bearer not accepted`; `epic wishlist:` a count, an `HTTP` code (the GraphQL operation or the
  `offer` field may be refused) or `the answer carried errors`. A Steam `no import (empty answer)` with a
  non-empty wishlist means the profile's game details are private.

## Synced profile (`set_events/`, `avatar.rs`, schema step 19)

The display name, handle and picture are the synced list `profile` (SYNC_SPEC A19): rows `name`,
`handle`, `avatar`, one `Set` each, newest wins per row, so the phone shows the PC's name and
picture and an edit on either side travels.

- **Source tables.** The name is `profiles.display_name` and the handle `account.handle` as before;
  the picture's synced copy is `profile_avatar (uuid, data, applied)`. `data` is a 256x256 PNG as
  base64 (`avatar::synced_copy`, capped at 512 KiB; a busy picture that would not fit travels at
  128x128 instead; since 0.1.1, before that always 128x128) or an empty string once the
  picture was removed. A copy that is too big, damaged or not a PNG is refused and the picture stays;
  only an empty string removes it. An app from before 0.1.1 refuses a copy over 128 KiB the same way. `applied` is the `data` the file on disk corresponds to.
- **Recording.** Every local edit calls `set_events::sync_lists` (`profile::set_name`, `set_handle`,
  `restore`, and `avatar::record` after a pick, a clear or an Undo). Rows are never derived from the
  file during a sync pass, so a picture that arrived from a peer is never re-encoded and recorded
  as a new edit (no echo). `record` writes `applied = data`, so the local 256x256 original is
  never replaced by its own copy.
- **Applying.** `write_profile` (called by `apply_remote`) takes a name or handle only if it passes
  `check_name` / `check_handle` unchanged, and an avatar only if `avatar::synced_valid` agrees
  (empty, or a base64 PNG of at most 128 KiB, 16 to 512 px a side, a full decode under a memory limit).
  A refused value is kept in `set_unapplied`, not applied and not recorded back, like any value this
  version cannot read. After `apply_remote`, `avatar::materialize` writes the arrived copy to
  `avatar.png` (temp file, rename) or removes it for an empty value, once per change (`applied`),
  deriving the data folder from the connection's file; an in-memory database does nothing. The
  page's address `art://localhost/avatar?v=<mtime>` changes with the file, so the new picture shows.
- **First open (step 19, `set_events::adopt_profile`).** A picture already on the device becomes
  its synced copy. A value another device already recorded is written here only where this device
  has none; a name, handle or picture held on both sides is kept and recorded now (so the later of
  the two devices to update decides) and neither profile is wiped.
- **What the Profile step records (`set_events::record_profile_seed`).** `set_display_name` and `choose_avatar`
  record a seed, and `clear_avatar` follows the removal rule below, when they get `first_run`. Everything the step
  writes in the run under way is this device's own *step value*. Each one, seed or edit, is marked with an `install`
  row `profile_step:<device>:<seq>` (`session_events::step_mark`), and only marked events count as step values
  (`own_live_step_values_of`). There are three rules:
  1. **A pick is a seed while nothing else holds the row.** A seed is recorded at wall time 0, the same kind of set
     the first-run weekly hours use. A name or picture somebody chose, here or on a device paired later, wins over
     it. When the step changes a value the person could see that this run's step did not put there, the change is an
     ordinary edit at a chosen wall time. That covers another device's value (chosen or seeded) and this device's
     own value from before the run: one chosen in Settings, or one an earlier run seeded or chose. "Run setup again"
     clears the marks (`forget_step_marks`), because what an earlier run left is the person's. Finishing a run keeps
     its marks, so the Undo of that finished setup can still take its values back; Settings edits are never marked.
  2. **Remove, or the Undo of a finished setup, of the step's own value takes it back.** The device's marked values
     for the row get `Reverted`, and the row is always projected from what the log then holds. So whatever held the
     row before the step stands, on this device and on every paired one, this device's own Settings value included,
     and so does a Settings edit made after the step. The projection matches the log, so the `sync_lists` that follows
     records nothing: no "" is ever recorded as a chosen removal there. Only when the log holds nothing for the row
     and the Undo puts back a value is that value recorded, as a seed. A removal of your own pick never affects others.
  3. **Remove of a value the step did not put there is a choice.** If the picture shown came from another device
     (or from this device before the run, an earlier run's seed included), the person removed a picture they could
     see. That removal is an ordinary edit that records "" at a chosen wall time, so a seed another device writes
     later cannot bring the picture back. This holds after pairing too (F3-4, kept on purpose): when the devices are
     already paired, Remove on the Profile step removes the picture you see, even one chosen in Settings on the other
     device.

  A name cannot be emptied on the Profile step (`check_name` refuses it), so only the picture reaches the removal
  branch. Undo can still empty both.

  Trade-off: taking back your own pick can bring back a picture that was there before. That happens when the
  pick had replaced a picture you saw, or when your own seed was showing because your device id beat the other
  device's seed. `clear_avatar` builds its answer after recording, so the picture now in place shows at once
  (F3-3). A second Remove then removes that picture as a choice (rule 3).

  Marks are pruned when they stop mattering: "Run setup again" and a switch to a new device id
  (`device_sync::take_new_id`) delete them all. They are local to the install (never exported, synced or backed up).

  Upgrading from a build that did not mark seeds (it counted every own wall-time-0 set as a step value): once per
  install, the first `record_profile_seed` or Finish runs `mark_open_run_seeds`. If a run is open, it marks this
  device's live name and picture seeds written after the device's newest own `onboarding_done` set that is either a chosen value (wall time above 0, like
  "Run setup again" writing 0) or 1 (Finish), each written only when the row changes. A wall-time-0 set of 0 is not a
  boundary: a first run mirrors its defaults that way after its first seed. So a run under way at the update
  keeps taking back its own seeds, and an earlier run's seeds stay the person's. A device with no own `onboarding_done` set that is chosen (wall time above 0) or equal to 1 has no
  boundary: a device that only wrote its fresh run's wall-time-0 0 (the log already held the value from another device,
  so "Run setup again" and Finish wrote nothing of their own), or whose sets were compacted away, falls back to marking
  every live own seed, which is how the old build behaved, for that one run only. The path that remains is a dev build
  that wrote unmarked seeds with the update landing mid-rerun on such a device: Remove on the step then retracts the
  earlier run's picture seed instead of recording the person's removal. No chosen value is lost. With no run open nothing is marked. Then `profile_step_seeds_settled` is set,
  and "Run setup again" or an id switch sets it too. Mixed versions: marks never leave the device, and a device only
  ever takes back its own events, so each device follows the rules of the build it runs. A peer on an older build
  still treats its own earlier-run seeds as its step's; its events reach this device as ordinary seeds, sets and
  `Reverted`, which every build applies the same way.
  Downgrade, then upgrade again: an older build ignores `profile_step_seeds_settled` and deletes only the `profile_step:`
  marks, so the flag survives. If the person runs setup again on the older build, the seeds it writes are unmarked when
  the newer build returns, because the settled gate returns early. They then count as the person's (Remove records a
  chosen removal, Undo keeps the typed value). No chosen value is lost. Downgrades are not a supported path.

  Tests: `profile::a_profile_set_on_first_run_*`, `a_settings_edit_after_first_run_is_an_ordinary_edit_*`,
  `undoing_a_finished_setup_*`, `undoing_a_setup_*`, `removing_*`, `typing_over_an_earlier_runs_seeded_name_*`,
  `the_profile_steps_marks_go_*`, `a_first_run_under_way_when_the_app_updates_*`,
  `run_setup_again_under_way_when_the_app_updates_*`, and two matrices. The first,
  `every_profile_step_picture_scenario_keeps_choices_over_seeds_and_takes_back_only_its_own_pick` (144 cases), covers
  every combination of:
  - A chosen, seeded or empty;
  - B's pick, pick then Remove, pick then Undo, or Remove of what shows;
  - no sync before, a sync before, or a sync after the pick;
  - both device-id orders;
  - two or three devices.

  The second, `every_profile_step_history_keeps_choices_over_seeds_*` (432 cases), covers every combination of:
  - the name or the picture;
  - B on a first run, or on "Run setup again" after an earlier run that left a value chosen in Settings or seeded;
  - A chosen, seeded or empty;
  - B's pick, pick then Remove, pick then Undo, or Remove of what shows (the name has no Remove);
  - a Settings edit on B after the step or not (for Undo, between Finish and the Undo);
  - a sync before the step or not;
  - both device-id orders.

  Each case is checked against a model of what each person meant: the newest value somebody chose on purpose
  wins; with none, the seed with the largest device id wins; with no seed, there is no value. The matrices also
  assert that a device never records an event it did not make, and the second one that a value is chosen exactly
  when the model holds a chosen value.
- **A projection of nothing is never a choice.** When the log holds no picture, `delete_row` deletes the
  `profile_avatar` row and the file (`avatar::forget`). It does not leave an empty row. The empty string in
  `profile_avatar` therefore always means a recorded removal. If an empty row is ever found with nothing in the
  log (for example, one left by an older version), `local_rows` reads it as no row, so sync never records it.
  Before this (round F3), a retraction on device B made device A write an empty row. A's next pass then recorded
  it as a chosen removal, which beat every seed, so a third device lost the picture it picked.

  The other synced rows already project nothing as no row:
  - name and handle are set to NULL, and the query skips NULL;
  - the nullable scalars are set to NULL;
  - list rows are deleted.

  The non-nullable scalars keep their value when the log holds nothing. No path retracts them, because
  `revert_prefs` always puts a value back. `shared_minutes` and a played `local_games` row are kept on purpose
  (see their sections).

  Test: `a_seed_retracted_after_a_sync_is_never_recorded_back_as_a_removal_*`.
- **Limits.** A picture that arrives from another device replaces the local one with the arrived copy (256, or 128 for a busy picture or a picture set before 0.1.1; shown scaled). Names filled from Steam's persona (`fetch_profile`, only when no name is set) are
  recorded like an edit on the next pass. Tests: `device_sync::adversarial_tests::profile`.

## Profile picture (`avatar.rs`)

The avatar disc (Year card, account menu, Settings, public page preview) can show a picture
instead of the initial. It is one file, `avatar.png` in the data folder. It is not in the Full
backup JSON (the Data section says so), not in the safety backup, and the public page is a local
preview that shows it on this device only. It does sync to paired devices, through a small copy
(see "Synced profile" below).

- **Picking.** Like Change cover, Rust opens the native dialog (`choose_avatar`) and reads the
  file; the page never names a path. `clear_avatar` removes it. Both answer with a `SettingsChange`
  and are undoable (`UndoEntry::Avatar` holds the previous PNG bytes), and both check the wipe flag
  first.
- **Validation.** Magic bytes (PNG or JPEG; SVG, GIF, text and anything else is "That file isn't a
  PNG, JPEG or WebP picture."), at most 8 MB (the read stops one byte past the cap), a real decode
  with the `image` crate under limits (8000 px a side, 320 MB of pixels, so a tiny file that claims
  a huge canvas is refused before it is allocated), at least 32 px a side. The result is the
  EXIF-rotated centre square, resized to 256x256 and re-encoded as a fresh PNG, so no metadata
  (GPS, camera, text chunks) and no trailing bytes of the original survive.
- **WebP.** The `image` crate is built with `png` and `jpeg` only: its WebP decoder (`image-webp`)
  was not available to the offline build. A WebP is recognised by its header and refused with "WebP
  pictures can't be used for a profile picture yet. Pick a PNG or JPEG." and the dialog does not
  offer it. Turning it on is the `webp` feature on the `image` dependency in `Cargo.toml` and one
  match arm in `avatar::process`.
- **Writing.** A `.part` temp file created with mode 0600 on unix, synced, then renamed over
  `avatar.png`. `current` and `url` use `symlink_metadata` and ignore a symlink or an oversized
  file, so a planted link can't make Moth serve another file.
- **Serving.** The existing `art://` handler gained one fixed route, `/avatar`, handled before the
  art-folder logic (`lib.rs::serve`). It takes no part of the request into a path: it reads
  `data_dir/avatar.png` or answers 404, so there is nothing to traverse, and `art://localhost/avatar.png`
  or `/avatar/..` fall through to the art folder rules (404). It uses the same headers and the same
  own-origin-only CORS as covers (`art_response`). The address is `art://localhost/avatar?v=<mtime ms>`,
  so a new picture is never cached stale. A data URI in the view was the alternative; the route
  keeps the views small (the Year view is fetched often) and the CSP already allows `art:` images, so
  the CSP is unchanged.
- **Data flow.** `moth-core` only carries the address it is given: `YearInput.avatar_url` becomes
  `Identity.avatar_url`, `AccountIn.avatar_url` becomes `AccountSection.avatar_url`, and
  `PublicPageInput.avatar_url` becomes `PublicPageView.avatar_url`. The `src-tauri` layer fills them
  from `avatar::url`.
- **Delete.** `delete_all::is_moth_entry` lists `avatar.png` (the `.part` suffix rule covers a
  leftover temp file), so Delete all data removes it. The Deals files (`itad_last_check.json`, the old
  `itad_last_check.txt`, `prices_shops.json`, `itad_commands::FILES`) are Moth's too: `is_moth_entry` reads that list, so a new Deals file is added in one place.

## Focus backends (`focus.rs`, P16-lite A39)

- The watcher asks a `FocusBackend` (`status()` for the debug console and the detection line, `active_pid()` once per
  poll) instead of shelling out itself. `focus::backend()` picks one per build: Linux X11 in-process through x11rb
  (`_NET_ACTIVE_WINDOW` on the root, then `_NET_WM_PID` on that window; a Wayland session or no `DISPLAY` is
  reported as unavailable with the reason), Windows `GetForegroundWindow` plus `GetWindowThreadProcessId` (a null
  foreground window, such as a locked screen, answers no pid), and an unavailable backend elsewhere.
- Linux asks no `xprop` subprocess any more: two of those per poll, with no timeout, could hang the watcher thread
  on a stuck X server. The X connection lives on one worker thread (`moth-focus-x11`) behind `focus::Asker`: the
  watcher waits at most 500 ms for an answer, and a worker still stuck on an earlier question gets no new one
  (the poll goes on without focus) until it answers. A failed connection is made again on the worker with the
  same growing pause as idle detection (`idle::Backoff`, 5 s doubling to 5 minutes).
- The watcher only asks when more than one game runs (`Poller::credit`): with one game or none there is nothing
  for the window to decide.
- The pid is walked up the parent chain to a game (`focused_appid`) exactly as before; only the source of the pid
  differs per system.
- The watcher thread does not start on a phone (`platform::DESKTOP_LOOPS`): its handle exists so commands still
  work, its health reads "stopped" and its log says "no process watcher on this device". The installed-game scan
  schedule and the run marker (`problems::start`) are skipped the same way, because Android ends an app without
  telling it and the missing marker would read as a crash on every start.
- Not done (still open in A39): a
  macOS backend (macOS is dropped) and a Wayland backend.
- Windows was written without a Windows toolchain at hand: it is checked by CI's Windows `cargo check` and has not
  been run on a Windows machine.

## Starting games (Phase 14)

- `moth_core::launch_plan::plan` decides how Play starts a game. Another launcher always starts it when
  one can (`launcher_url`: Steam; Heroic and Lutris installs; installs a store's own launcher made, such
  as GOG Galaxy and the Epic launcher). Only otherwise does Moth start it (`Spawn`): the program chosen in
  "How it starts" (`launch_configs`), else the install's own (a hand-added program, a GOG play task in a
  plain folder). A hand-added folder with no program is `NeedsSetup` (a timer until a program is
  chosen); a game not installed here gets its store URL or a timer.
- `launch_setup.rs` (14b): "How it starts" on the game card. `get_launch_setup` walks the install folder
  (4 levels, 4,000 files, hidden folders skipped) for `moth_core::launch_setup::candidates`;
  `set_launch_program` checks the program like any start (inside the folder, not a shell) and trusts it;
  `reset_launch_program`; `pick_launch_program` opens the file dialog in the game's folder. Changes are
  undoable (`UndoEntry::LaunchConfig`). The card line ("Opens in {}.", "Starts {} directly." and the others), the
  umu note, the emulator default ("Like the other {} games") and the Advanced labels come from moth-core in the
  reader's language (`repo::language`); launcher and system names stay as they are, and the launchers named with an
  article ("the Xbox app") have whole sentences of their own. "Proton" is a name and is not translated.
- `launcher::facts` reads `installed_games`, the hand-picked program in `exe_paths`, and GOG's
  `goggame-<id>.info` (`gog_play_task`: the primary file task, paths kept inside the install folder).
- **Following a launched game on Windows (P16-lite A41).** On Linux the start's marker in `/proc/<pid>/environ`
  tells which processes belong to the game. Windows has no equivalent, so `launcher_job.rs` puts the started
  program into its own Job Object right after the start; the game's processes are the job's members
  (`QueryInformationJobObject` with the process-id list, up to 512), whatever their parent. A `Marker` answers
  "does this pid belong" from the job where there is one and from the environment marker where there is not;
  `tree_alive`, `pid_owners` and the umu check all use it. A child the program starts in the few milliseconds
  before the assignment is not in the job (the parent chain still catches it), and a system that refuses the job
  (older than Windows 8 inside another job) falls back to the parent chain. macOS is dropped, so no process-group
  equivalent was built. Not run on Windows.
- Reading environments is the costly part on Linux (one `/proc/<pid>/environ` per process, every poll). A `Marker`
  builds the entries it looks for (`MOTH_LAUNCH=<token>`, `WINEPREFIX=<prefix>` as configured and resolved) once,
  and `marks_process` never opens another account's process (it cannot carry the start's environment and is not
  readable) or a helper (`process_helper`: a browser or URL opener's marker never counts). `RootWatch` refreshes
  its snapshot with the watcher's own refresh kind (`watch::refresh_processes`: no threads, owners read).
- `launcher::start` re-checks the program (exists, still inside its folder, not a shell or system
  program: `programs::check_launch_text`), runs it with no shell in its own process group, with the
  marker `MOTH_LAUNCH=<token>` in its environment, and writes its output to
  `logs/games/<appid>-last.log` (1 MB cap, last run only). A program picked by hand asks once
  (`launch_trust`). An emulated game's emulator is checked too (`checked_emulator`: it exists, is resolved, and is
  not a shell or an interpreter); unlike a game's program it may be in the system's folders (`/usr/bin/retroarch`,
  `/usr/bin/flatpak`), so only that one rule is waived.
- The log is checked every 15 s while Moth follows the game. Past the cap, Linux drops the front in place
  (`fallocate` collapse range on ext4 and xfs; elsewhere, such as btrfs and tmpfs, a punched hole that frees the
  blocks and keeps the length), so the game's own appends are never lost or put out of order. Other systems read
  the tail, read again what arrived meanwhile, empty the file and write the tail back.
- Tracking: the live session starts at once as `LiveSource::Launched`. `launcher::running` tells the
  watcher the game runs while the started process, a descendant of it, or (Linux) any process carrying
  its marker is alive, so a starter that hands over to the real game is still followed.
- A start whose processes are all gone within 10 s, or that exits with an error within the first
  minute, is a failure (`start_failed`): the live session is dropped unsaved and `launch-failed` carries
  one sentence (`failure_reason`) to a toast with "Use a timer instead" (`play_timer`). A program that is
  gone before the start (`launcher::checked_program`) gets the same sentence in the reader's language:
  `spawn::start` reads the language first and passes it in, and so do Launch setup's `save` and
  `pick_launch_program`. A program that isn't a game's own, or has left the game's folder, is said in
  that language too.


## Launchers on this computer (Phase 14a2, `src/launcher_places.rs`, `moth-core/src/installed/{heroic,launchers}.rs`)

- Heroic and Lutris are local launchers, not stores: "connecting" one means Moth finds it. Both the
  watcher's launcher check (`watch::sync_launchers`) and the installed scan read through
  `launcher_places::discover`, which takes every place `moth_core::installed::locations` lists for this
  OS (native, `XDG_CONFIG_HOME`/`XDG_DATA_HOME`, Flatpak, `%APPDATA%\heroic`, macOS Application
  Support) plus the folder the person chose, each read once (compared after `canonicalize`).
- Heroic's four record files: Epic (`legendaryConfig/legendary/installed.json`), GOG
  (`gog_store/installed.json`), Amazon (`nile_config/nile/installed.json`, titles from
  `nile_config/nile/library.json`) and sideloaded apps (`sideload_apps/library.json`, `{"games": [...]}`).
  The Amazon and sideload shapes were checked against Heroic's source (`storeManagers/nile`,
  `storeManagers/sideload`). Amazon and sideloaded games become `local:<slug of the title>` games
  started through `heroic://launch?appName=…&runner=nile|sideload`. A missing record file is nothing installed (`launchers::record_text` for all four: nothing at the path, and no link to nothing on the way); one that cannot be looked up (a folder on the way without search permission, a link to nothing, where `Path::exists` used to answer "missing" for Epic and GOG) or that is there but cannot be read whole (over its cap, unreadable, not UTF-8 or not JSON, as while Heroic rewrites it) makes that folder's read unknown (`read_heroic_games_checked` answers `None`), so the scan takes back none of its installs and the watcher adds none of its games until a later read. Amazon's `nile/library.json` counts as a record file: an Amazon game's appid is the slug of the title it gives (`local:quell`), so one that is there but unreadable would turn the game into another one named by its product id; a missing one still names the game by its id. A broken Epic or GOG title catalogue (`store_cache/*_library.json`) only loses names.
- `launcher_prefs (launcher PK, enabled, folder)`: the Settings switch ("Use Heroic's games") and the
  chosen folder; the default (on, no folder) keeps no row. A switched-off launcher is still found and
  counted in its row, but its games are not fed to the watcher or the scan. A chosen folder is checked
  like a game folder (`installed_scan::check_folder`) and must hold the launcher's records
  (`launchers::looks_like`: Heroic's store folders, Lutris's `pga.db`). Changes are undoable
  (`UndoEntry::LauncherPref`) and ask for a rescan.
- Settings → Stores shows the rows (`LauncherRows.tsx`); a launcher that isn't found sits behind one
  "Other launchers" line, so a Windows person without Lutris sees no dead row.

## Windows games on Linux (Phase 14c, `src/proton_run.rs`, `moth-core/src/{proton,start_failure}.rs`)

- The plan (`launch_plan::plan`) answers `Proton(program)` for a Windows program (`.exe`) on Linux
  when `umu-run` is installed, and `NeedsSetup(NeedsUmu)` when it isn't (Play keeps the timer and
  shows the `UmuHelp` card once in Needs you). Games another launcher starts never reach this: Steam,
  Heroic and Lutris keep their own Wine and Proton set-up.
- The command is `moth_core::proton::command`: `[gamemoderun] umu-run <game.exe> <args…>` with
  `WINEPREFIX=<data>/prefixes/<appid>`, `GAMEID`, `STORE` and, when chosen, `PROTONPATH`, plus the
  person's Advanced variables (names `[A-Z0-9_]+`; Moth's own names can't be overridden). No shell.
  Checked against umu-launcher's README (1.4.4): `GAMEID` defaults to `umu-default`, `STORE` to `none`.
- `GAMEID` comes from the umu database
  (`umu_api.php?codename=<lower-case id>&store=<gog|egs|itchio|…>`, answering
  `[{"title", "umu_id"}]`, the call Heroic's `getUmuId` makes), kept in `umu_ids`; a hand-added game
  has no store and uses the default without asking anyone. An offline lookup isn't kept.
- Tracking: a Proton start also follows any process whose environment carries the game's
  `WINEPREFIX` (`launcher::marked`), since Proton's processes run in the Steam runtime container and
  their parent chain may not lead back to `umu-run`.
- `launch_configs` gained `proton`, `env` (JSON pairs) and `remembered`. "Advanced" in "How it
  starts" (`set_launch_advanced`) shows only for a Windows game on Linux. The Protons offered are the
  folders with a `proton` file in Steam's `compatibilitytools.d` (native, Flatpak, Snap, system) and
  `steamapps/common`. Snap Steam (`~/snap/steam/common/.local/share/Steam`) was added on 2026-11-25, the
  root the installed scan already read since 2026-11-24, so a PC with only Snap Steam is offered its Protons.
- "When a game won't start": `start_failure::classify` reads the end of the last-run log (no disk
  space, anti-cheat, no Vulkan, a broken prefix, a missing library, else "closed right after
  starting"), and `start_failure::fixes` orders what to try. `launch-failed` now carries the cause and
  the fixes; the card (`WontStartDialog`) shows the first and folds the rest.
  - "Start fresh" (`start_fresh`) renames the prefix to `<prefix>.old-<date>`, never deletes it;
    Undo moves the fresh one aside to `.fresh-<time>` and puts the old one back.
  - "Try another Proton" (`play_with_proton`) starts once with that Proton; if the game outlives the
    failure window, `launch_setup::remember_proton` keeps it and the card line says so. It writes only if the saved row is still the one seen at the start, read and written in one transaction, so a choice saved in the meantime wins. Saving a program in "How it starts" keeps the install's own working folder when the program is the install's (compared after resolving both paths).
  - "Report a problem" opens Send a report. The game-start log is no longer attached (the report carries the
    log tail, which already holds the launch lines).
- The Tracking status line (`get_proton_status`, Linux only) opens the support check
  (`get_windows_support`): umu-launcher and its version, Vulkan driver files in `icd.d`, free disk
  where the prefixes live (`sysinfo::Disks`), GameMode (optional).
- Delete all removes `prefixes/` with the rest, and its confirmation says those hold the saves of
  Windows games Moth started.

## Store hand-offs (Phase 14d, `src/handoffs.rs`, `moth-core/src/handoff.rs`)

- "Open install folder", "Uninstall…" and "Show in store" sit under "How it starts" on the card's
  Details tab, behind the Tracking switch "Folder and Uninstall on the game card" (on). The same switch
  hides Install (below) and the line that stands in for it. Each shows only when it can do something.
- Uninstall never deletes anything: it hands off to whatever installed the game. Links where the
  launcher has one (`steam://uninstall/<id>`, GOG Galaxy's game page, Windows' Installed apps via
  `ms-settings:appsfeatures`), and one sentence on where to do it where it hasn't (Heroic's protocol has
  only `launch`/`ping`, Lutris none for removal, the Epic launcher's isn't documented). A game Moth
  only knows by folder says Moth didn't install it.
- Show in store: Steam's page by id; GOG Galaxy's page on Windows; on Linux, and for Epic and
  itch.io, a store search by name (Moth keeps no store slugs); the Microsoft Store's search on Windows.
- Install (G3, 2026-11-14): for a game a store library holds (`owned_games`) that Moth doesn't list as
  installed. Moth installs nothing; it opens the launcher and the toast says what happens there. Steam:
  `steam://install/<id>` (Steam asks where), only when Steam is on this computer
  (`installed_scan::steam_found`: one of the Steam roots the installed-games scan reads, registry included
  on Windows, holds `steamapps/`; Flatpak and Snap Steam count, see "Default locations" above). A phone never gets Install (Android reports itself as Linux; no
  launcher there installs a PC game). Where Install is missing for an owned Steam game, Details → On this
  computer says "Install it from Steam on a computer." (phone) or "Install it from Steam. Moth can't find
  Steam on this computer." (PC) instead of showing a button that can't work. GOG and Epic: Heroic, when one of its folders is found
  (`launcher_places::places`) and its switch in Settings → Stores is on. Heroic's protocol has no install
  action, but `heroic://launch` on a game that isn't installed asks "Is Not Installed, do you wish to
  Install it?" and opens its install dialog (`src/backend/protocol.ts`, read 2026-11-14). It needs the
  store signed in inside Heroic. Heroic knows Epic games by Legendary's app name, while Moth's `epic:` id
  is the catalogue item, so Install reads Legendary's `legendaryConfig/legendary/metadata/*.json`
  (`metadata.id` → `app_name`, at most 5000 files of 4 MB) when pressed; when Heroic doesn't list the
  game, the store page opens instead and the toast says so. itch.io: the itch app, when a `db/butler.db`
  is in one of its folders, through `itch://install?game_id=<id>` (`src/main/reactors/url.ts`); it may
  ask which download. Without Heroic or the itch app there's no Install button: Show in store is the way
  (on Windows GOG's opens in Galaxy, which has its own Install). Xbox, PlayStation, Switch and local
  games get none. *Unverified on a real machine*: the Heroic and itch links were read from their source,
  not clicked.
- Xbox app start (Windows): `launcher::xbox_app` reads the package's `appxmanifest.xml` (identity name,
  publisher, application id), hashes the publisher (SHA-256 over UTF-16LE, first 8 bytes) into the
  13-character publisher id (`handoff::publisher_id`, checked against Microsoft's own `8wekyb3d8bbwe`)
  and the plan opens `shell:AppsFolder\<name>_<id>!<app>`. An Xbox install with no readable manifest
  stays Moth's to start.

## Emulated games (Phase 14e, `src/emulators.rs`, `moth-core/src/emulation.rs`)

- A new namespace, `emu:<system>:<slug>` (`Store::Emulated`): no cloud store, never synced or
  reconciled, never classified as a not-game; Year counts it like any other game.
- Settings → Tracking, "Emulated games": folders (`emu_folders`, checked like game folders), each with
  the system it holds (SNES, PlayStation, PlayStation 2, PlayStation 3, GameCube / Wii, PSP, Game Boy Advance,
  Nintendo DS). A scan (on add, remove or "Look again") reads each folder three levels deep
  (`emulation::games_in`): the system's file types only, names cleaned the No-Intro way with the region
  kept, multi-disc sets as one game started from their `.m3u` (else disc 1). Each game is a
  `local_games` row (the Library) plus an `emu_games` row (file, folder, original name, own emulator).
  A file that's gone drops its `emu_games` row; the game and its play stay. A file tagged Demo, Beta, Proto,
  Prototype, Sample, Hack, Unl, Unlicensed, Pirate, Kiosk, Promo, Alt or Bootleg is its own game ("Game (Demo)"),
  so it never hides the real game and is never the file the real game starts; revisions of a tagged release
  merge among themselves as usual.
- Emulators are found on PATH, at their Windows installers' default places, or as Flatpaks
  (`flatpak run <id>`). Presets are argument lists, checked against each emulator's source:
  RetroArch `-L <core> <file>` (core picked per system from the installed `*_libretro.*` files),
  DuckStation and PCSX2 `-batch -- <file>`, Dolphin `-b -e <file>`, RPCS3 `--no-gui <file>`, melonDS, mGBA and
  PPSSPP `<file>`. Each system uses the person's choice (`emu_choice`) or the first found; each game can
  choose another ("How it starts").
- Play: `launcher::start` with `StartRequest::emulator`: the game's file is checked inside its folder
  like any program (it must still be there, inside the folder the person added), then `{file}` is
  filled in. Tracking is the 14a process tracking, attributed to the game. Started outside Moth, the
  watcher matches an emulator whose command line names a game's file (`emulators::files` joins the
  watcher's program list through `watch::with_emulator_files`, used by the per-poll matcher and the
  start-up recovery alike, so a game started in RetroArch from the person's own launcher is recorded;
  the files are `emu_games` rows written when a folder is added, one query a poll, no folder walk; the
  registered-executable folders that silence "unrecognized program" stay those of `exe_paths` alone); an emulator with no known file in its command line is ignored.
- Covers: libretro-thumbnails' `Named_Boxarts` by system and original file name (`&*/:\`<>?\|"` as
  `_`), fetched after a scan through the art allow-list (`thumbnails.libretro.com` added), behind the
  same "look up art" switch as Lutris; a miss is remembered.
- Moth never downloads games, BIOS files or cores, and never says where to get them.

## Cloud gaming (Phase 14f, `src/cloud_play.rs`, `moth-core/src/cloud.rs`)

- "Also on" on the card's Details tab: the game's links to Xbox Cloud Gaming and GeForce NOW
  (`cloud_links (appid, service, service_id, url)`, one per service). The person pastes the link the
  service's site shows; `cloud::parse_link` keeps only the service's game id and builds the link Moth
  opens: NVIDIA's documented deep link (`play.geforcenow.com/games?game-id=…&utm_source=moth&
  utm_campaign=play`) or the address Xbox Cloud Gaming streams from
  (`www.xbox.com/play/launch/<slug>/<product id>`, not documented by Microsoft). Anything else, and
  any non-https or look-alike host, is refused.
- "Play on Xbox Cloud" (`play_cloud`) opens the link in the browser and starts a timer on the
  service's device ("Cloud · Xbox", "Cloud · GeForce NOW"): `live_devices` holds the device for the
  running session and `live::persist_ended` writes it to the saved session, so the game's one total
  and its device split include cloud play. Play itself opens the cloud when nothing on this computer
  can start the game and it has exactly one cloud link.
- Moth can't see a browser tab, so the timer ends at Stop or with the "Time's up" note. Idleness never
  ends it (keyboard and mouse say nothing about a stream), but a sleep gap does: `Live.ends_on_sleep`
  (set by `LiveState::start_cloud_timer`, `Action::StartCloudTimer`; absent in older saved state, so
  false) ends the session at the last poll before the gap, since a sleeping PC can't stream. Console
  and by-hand timers keep running through both idle and sleep. Switching games inside the service can't be seen either: the end of a cloud session
  emits `cloud-session-ended`, and a toast says "Played Forza on Xbox Cloud for 1h 12m." with "Change".
- Out of scope: the services' own play-time numbers (no API), streaming inside a Moth window, and
  finding which games a service has (no public catalogue): linking is by pasting.

## First run model (`moth-core/src/first_run/`, Phase 13c step 1)

The step list depends on the case, so a reload while the import runs can take the current step away
(Starts tonight when games arrive, Lighting when the import ends empty). The page then moves to the
first step at or after its place in the flow, else the last one (`resumeStep`), and Back/Continue find their
neighbour by flow place (`Step::rank`, `FLOW` in `steps.ts`), not by position in the list or by stored ordinal:
Profile's ordinal is 8 but it comes second, and the desktop Steam library step's is 11 but it comes third. A step whose part of the view is missing shows a
"Loading…" card with Continue (Finish on the last step) instead of a blank dialog. A finish whose
first pick failed to start puts the reason (`play_error`, or the `PlayResult`'s `problem`) after the
landing toast, which keeps its Undo.

Pure data in, plain views out; nothing here reads a clock, a file or a store. `first_run::build(input,
name_step)` returns one `FirstRunView` (case, steps, stores, evenings, lighting, reveal, first
three, "starts tonight"). The fixtures in `app/src/api/fixtures/first_run/` are that view for each
`Case`, written by `fixture_first_run.rs` from synthetic libraries; nothing globs them yet, so they
never reach `dist`.

- **Case** (one per run, most specific first): `Importing` (no games yet, but a store is importing
  or waiting for its login: the steps stop at Lighting, which says "Your games are still arriving"
  with the count so far, and never claims "no stores") > `NoStores` (nothing connected, or connected
  and finished with no games) > `Tiny`
  (1 to 5 games) > `Huge` (2,000 or more) > `NoHours` (no connected store reports play time) >
  `StoreFailed` > `EstimatesLoading` (lengths pending and some game has none) > `Usual`. A failed
  store's note and a pick's "Estimating…" appear in any case. The reveal's 600-cover sample applies
  to `Huge` only: the frames draw a 1,250-game library whole and sample a 5,012-game one.
- **Reveal numbers** (frame 1u, in order, a rule whose condition fails is skipped): 1 games counted
  once (the big number and sub line; "N you own twice" from 5 games with two copies); 2 hours from
  stores, 5h or more, always "before Moth" (one or two stores are named, more say "your stores": that case has its own
  whole sentences, "From your stores, before Moth" and "{}h played, from your stores, before Moth", because German,
  Russian, Polish and the other case languages decline the phrase after "from"; `reveal::hours_source` returns `None`
  for it); 3 the lit cover, top game at 10h or more ("more than your
  next N games put together" for N of 2 or more, else "N% of all your hours", nothing if one game
  holds them all; with no hours the newest installed, never started game); 4 nearly done, over 80%
  and under 100% with a known length (named when alone, and always named in a tiny library); 5 in
  the dark, 10% or more never started, only when stores give hours; 6 installed and ready; 7 the two
  biggest genres by game count, only with no hours, then an "Estimating…" tile while lengths arrive;
  8 the pace sentence (the closing line, not a tile). The grid takes the list from the top, four
  tiles (three for `Tiny`).
- **Pace sentence**: the started games with a known length, hours left over hours a week, through
  `plan::duration_label`, always "about". With none, it says Moth learns the pace (naming the stores
  that give no play time when none do).
- **First three**: nearly done (highest progress from 80% up to, not including, 100%), short and
  installed (least time left among installed, never started games *with a length*), closest to what
  you love (highest `planner::wishlist_taste_match_pct` among never started games, above 0). A slot
  with no candidate is dropped. With no hours anywhere, never started installed games fill the
  remaining places (newest install first). A game is never picked twice; each slot lists up to three
  alternates for Swap. A pick with no length says "Estimating…" and is left out of the plan line.
- **Plan line**: `plan::plan` with 2 lanes; the first pick is "tonight" when 2h or less is left,
  the rest "around <date>"; the line ends by saying the dates are estimates, or, when a pick has no
  length yet, how many lengths have arrived.
- **Copy rules, enforced by `fixture_first_run.rs`**: no `!` in any generated string, none of a
  short blame-word list, `would take` always with "about", every pick time starts with `~` or is
  "Estimating…", every plan line says "estimate".
- **Stores and Sources steps** (v22 D1, `first_run/sources.rs`): screen 1 has Steam, Epic and GOG tiles, screen 2 has itch.io, Xbox, PlayStation and Nintendo plus the pairing card and the folder and nearby-device suggestions (`shared_folder.rs`; `onboarding::NearbyProvider` is `pair_discovery::LanNearby` since D2; `NoNearby` remains for callers that must not touch the network). Each tile carries a `ConnectorLine` from the shared connector state machine. The Steam and Name steps are gone.
- **Due**: `is_due(done, games, sessions)` is false for any library that has games or sessions,
  whatever the flag says.
- **Steps**: eight screens under seven dots on a phone (Hello, Profile, Stores, Evenings, Lighting, Reveal, First three, Starts tonight), nine under eight on a desktop, where the Steam library step comes after Profile (see "First run: the Steam library step"); with no stores, Lighting, Reveal and First three give way to `StartsTonight`. "Where do you play?" (`Stores`) holds every store, the consoles, the pairing card and the optional price key on one screen (2026-12-02, Nenad: one page instead of "Where do you play?" plus "Anywhere else?"). `Step::Sources` stays in the enum only so a saved ordinal 2 resumes on Stores; `steps()` never lists it.

## Remote Play (Phase 15a, `src/remote_play.rs`, `moth-core/src/remote_play.rs`)

- Streaming your own console to this computer counts as play on that console. Each watcher poll looks
  for a streaming app by process name (`remote_play::running`): PS Remote Play (`RemotePlay.exe`,
  Sony's own), chiaki-ng (`chiaki`, PlayStation) and Greenlight (`greenlight`, Xbox). The last two are
  community-made and carry the "Unofficial · Experimental" tag (`.m-unofficial`) wherever they show.
  The Xbox app's own console streaming runs inside the same app as PC games and the store, so it can't
  be told apart and isn't detected.
- `remote_play_open` holds a stream in progress, with `last_seen` (an additive column; older rows read as
  last seen at their start) updated by every poll that sees the app. A stream ends where it was last seen,
  not where Moth noticed it gone: the end is at most one poll (10 s) after `last_seen`. A gap of over two
  minutes (`STREAM_GAP_SECS`) between polls that saw the app (the PC slept, or Moth was closed) ends the
  stream at `last_seen`, and an app still running then starts a fresh stream; that end is *uncertain*, and so
  is a stream longer than ten hours (`MAX_STREAM_SECS`). An uncertain end is never saved on a picked game: it
  is asked about, with the times shown. When the watcher starts, `remote_play::recover` closes streams left
  open by a Moth that quit or crashed the same way (at `last_seen`, never now), and Moth quitting leaves the
  row for it. Nothing is polled while "Detect games" is off or the tray's pause window is open
  (`watch::detection_allowed`); an open stream then ends at its last sighting once detection is back. When
  the app closes (after at least two minutes, `MIN_STREAM_SECS`):
  - with a game picked on its card ("Play on PS5 (PS Remote Play)", `remote_play_picks`, valid for ten
    minutes), the stream is saved at once on the console's device (PS5, Xbox Series X), source
    `remote_play`;
  - otherwise it waits in `remote_play_pending` as a question, "What did you play on PS5?", shown at
    once (`remote-play-ended`) and kept in Needs you until answered. The console's recent games come
    first, then other recent games. "It wasn't a game" drops it. Nothing is ever saved on a guessed
    game (Nenad, 2026-10-16).
  - a pick made while a stream is open (for another game than the one the stream began on) ends that stream at the pick and starts a new one; when the open stream had no pick, the part before the pick is asked about as a question like any other stream.
- The card button shows for a game already played on that console, when the app is installed (PATH,
  its installer's default place, a macOS `.app` or a Flatpak). It opens the app; picking the game inside
  it is the person's.

## Experimental connectors (Phase 15b–d, `src/unofficial_connectors/`, `moth-core/src/{unofficial,psn,nintendo}.rs`)

Files: `mod.rs` (the version and interval constants and the re-exports callers use), `state.rs` (the switch,
the `unofficial_state` row, buckets, the secret), `net.rs` (`Failure`, `Net`, `Ctx`, the shared clients and
answer readers), `locks.rs` (`ALL`, `ONE`, `running(c)`, `Claim`), `lifetime.rs` (the lifetime-minutes pipeline
PlayStation, Xbox Live and EA share), `library.rs` (`apply_library_in`, the library-only shape: owned games
without play time, used by Nintendo's bucket and by any store that lists games but not hours), `psn.rs`, `nintendo.rs`, `pass.rs` (recording an outcome, `sync_pass`,
the routines and phone passes) and `commands.rs` (the view and the Tauri commands); tests in `tests.rs`.

- PlayStation and Nintendo Switch play time (and, later, Xbox Live in G5 and the EA app in G9, below) through services their companies haven't published.
  Unofficial and experimental, and said so everywhere (Nenad, 2026-10-16):
  - one switch, "Show experimental connectors" (`experimental_connectors`, off by default). While it's
    off, `buckets()` returns nothing, so their games don't show; their rows don't show; nothing syncs;
  - the "Unofficial · Experimental" tag on every row, the connect dialog and the card's device legend;
  - the connect dialog shows the warnings first, and Connect waits on "I understand".
- Each connector keeps its sign-in token in `<id>_auth.json` (through `secrets`: keychain or Keystore, with an owner-only file fallback on desktop), sent only to its
  company. Its state is in `unofficial_state` (connected, last sync, last error, `broken_in`).
  Disconnect deletes the file and keeps the games and hours.
- Failures come in five kinds: unreachable (retried next time), sign-in (says so, retried), changed
  (the service's reply no longer has the expected shape), local, and wiping. Only a changed reply sets
  `broken_in` to the running version, shows "Stopped working · Sony changed something", and stops
  syncing until a newer version runs (`unofficial::may_sync`).
  - **Local** (`Failure::Local`): Moth couldn't save on this computer (the rotated token file, SQLite
    busy or constraint errors in `apply_psn` / `apply_days`). Nothing changed upstream, so the row only
    shows `unofficial::couldnt_save` ("Couldn't save Sony play time on this computer; Moth tries again
    later."), `broken_in` is untouched, and the next scheduled or manual sync retries.
  - **Wiping** (`Failure::Wiping`): `Ctx::go()` checks the Delete all flag before reading the secret,
    before each network step and before every secret or database write. A stopped sync records nothing
    and writes nothing, so a rotated token is never written back after the wipe removed
    `<id>_auth.json`. Delete all raises the flag, then `wait_for_running_syncs()` takes the `ALL` lock
    for writing; every sync, connect and disconnect holds it for reading (`running(c)`), so no connector
    is mid-write when the folder is wiped.
  - **One sync per connector** (`Claim`, per data folder and connector, taken before waiting on
    `running(c)`): a second Sync now answers at once with `Failure::Busy` ("PlayStation is already
    syncing."), the routines thread's `sync_due` skips silently, and a refused attempt records nothing
    on the row. `running(c)` takes that connector's own mutex (`ONE`) plus `ALL` for reading: a long
    trophy or achievement pass on one connector no longer holds up a Disconnect or sync of another (it
    used to be one global `RUNNING` mutex), while Delete all still waits for all of them. `sync_pass`
    records the outcome (`record_at`) while still holding `running(c)`, so a Disconnect of the same
    connector waiting on it runs after the outcome is noted and is the last write.
    `apply_psn` and `apply_days` open `BEGIN IMMEDIATE` and read their baseline (`psn_minutes`,
    `switch_play`) inside it, so even a writer outside this process cannot make a gain count twice.
  - Syncs take their services, flag and clock through `Net` and `Ctx`, so tests use `stub_http`.
- Owned games live in their own store-account bucket (`playstation:me`, `switch:<naId>`), so they join
  same-named games from other stores through the usual copy grouping.
- **PlayStation** (`ps:` appids, `psn-api`'s flow): the pasted `npsso` gives an access code
  (`authorize`, cookie, no redirect followed), exchanged for an access and refresh token; each sync
  refreshes and saves the new refresh token. The title list's `playDuration` is lifetime minutes:
  - stored as the copy's store hours, so the first sight of a title is "before Moth" (no session);
  - `psn_minutes` keeps the last total per title, and a later gain becomes one session on PS5 or PS4,
    source `playstation`, ending at the title's last-played time;
  - connecting keeps `psn_minutes` for the same account (play during the gap is recorded); only a different
    account clears them (see "Baselines" below and `finish_psn_connect`).
- **Nintendo** (`switch:` appids, `nxapi`'s flow): a PKCE sign-in in the browser (`start_nintendo_login`
  keeps the `state` and verifier in `NintendoLogin`); the person pastes the
  `npf54789befb391a838://auth#…` link back and only a link with the same `state` connects. The session
  token is kept; each sync gets an access token, lists the devices and reads their daily summaries:
  - one session per game per day, source `nintendo`, on the Switch, at noon in the console's time zone;
  - `switch_play` keeps, per (console, date, application id), the minutes recorded and the start
    `append_session` actually wrote. `parse_daily` is given each console's device id, so two consoles
    playing one game on one day are separate days. A grown day is replaced by deleting the session at
    its stored start, never a recomputed noon (`append_session` moves a taken start by whole seconds,
    so a second game that day sits at 11:59:59 and a recomputed delete would miss it and double the
    hours). Sessions still show the device "Switch": the console key lives in `switch_play` only.
  - Migration: the old `switch_days` (no console, no start) is copied into `switch_play` under console
    `unknown` with no start and dropped (`db::migrate_switch_days`). The first console that reports a
    day with an `unknown` row adopts it. A row without a stored start heals once: its old session is
    found by game, `source = 'nintendo'` and the noon window (`MAX_START_NUDGE_SECONDS`), skipping any
    start another recorded day owns, then the new start is stored. This also removes duplicates the
    old bug left behind.
- The background routine thread (`routines.rs`) calls `maybe_sync_all` after the store sync; a connector
  syncs when its last sync is 12 hours old (`SYNC_EVERY_HOURS`), the switch is on and the
  "Sync automatically" setting (`auto_sync`, default on) is on, checked before any network call.
  "Sync now" is manual and ignores `auto_sync`. Neither runs while Delete all does.

### Review fixes: fetch completeness, baselines, response classes (2026-10-17)

- **PSN fetch completeness.** `psn_titles` reads up to `psn::MAX_PAGES` (50 x 200) and answers a
  `PsnList { titles, unreadable, complete }`. `complete` is true only when the last page had no next
  offset. `apply_psn` always adds and updates the titles it was given; it removes library rows (and
  their `psn_minutes` baselines, in the same transaction) only after a complete, non-empty list, so a
  cut-off or `{"titles":[]}` answer never empties the Library. The log line says "partial list".
  A row that cannot be used never counts as removed: one with a title id but no name joins `unreadable`
  (still listed, baseline and library row kept), and one with no usable id is counted in
  `PsnList.skipped`, which makes the list incomplete for deletion purposes (nothing is removed while any
  row was skipped). `connect_nintendo` records a failed first sync on the row (`record`, same classes as
  a scheduled sync: unreachable text, "stopped working" for a changed service), so Settings shows why
  instead of a quiet connected row.
- **Baselines (`psn::plan`, pure).** `psn_minutes(appid, minutes, lower)`. A reconnect keeps them when it is
  the same account, so play during the gap is recorded (gains are cut to the time since the last good
  sync plus 60 minutes; an excess is dropped as not play). The account is `account_id`/`user_id` from the
  access token's claims (never `sub`); when either side is unknown the lists are compared instead: at
  least 80% of the baseline titles present means the same person; another account clears
  `psn_minutes` and the PlayStation library bucket. `unofficial_state.identity` keeps it (also after
  Disconnect). A good first sync after a reconnect resets the backoff.
- **Bad reads.** A missing or garbled `playDuration`, or a total outside 0..=6 000 000 minutes, makes the title
  "unknown": it is left as it was (a never-seen one is stored as `UNKNOWN_MINUTES` so it can't later look
  brand new, and a corrupt stored total is repaired without credit). A lower total keeps the old baseline and
  is noted in `lower`; a second sync that reads it again (not lower than the first reading) accepts it.
  A title first listed after the last sync, last played after it, whose whole total fits in the time since,
  is play with Moth; one that doesn't fit is hours before Moth. Duplicates merge to the largest total and
  latest play.
- **Response classes (`text`, `json_text`, `read`).** Only JSON of an unknown shape is `Changed` at once.
  A 200 that isn't JSON (portal), a 5xx, a timeout: `Unreachable` ("Couldn't reach Sony"). A 429 is
  `Limited(secs)`, worded the same; its `Retry-After` (an hour by default, at most a day,
  `fetch::retry_after_secs`) is kept in `unofficial_state.retry_at` and the routines leave the connector
  alone until then. 404/410/400 on a data call: `Gone`, counted in `unofficial_state.changed_count`; the
  third in a row marks the connector broken, any good sync resets it. 401/403 (and 400 on token calls) are
  the sign-in problems. Every failure the person can't fix by waiting less (`SignIn`, `Unreachable`,
  `Limited`, `Gone`, `Local`) feeds `fail_count`/`last_fail`, so automatic tries back off (1 h doubling,
  at most a day) instead of calling a failing service every routines tick; only `SignIn` asks to sign in
  again, and a manual Refresh always tries. A good sync resets all of it. `unofficial_state.sign_in_expired`
  marks that the last recorded failure was `SignIn`, so the row reads "sign-in expired" with Reconnect in
  every language (`last_error` holds the translated sentence, which `error_catalog::classify` only knows in
  English); the next recorded outcome sets or clears it.
- **Transport.** `client()` hands out two shared, pooled clients (`OnceLock`; the token one never follows a
  redirect) with a 10 s connect timeout. A transport error is logged with `without_url()` before it becomes
  `Unreachable`. `json_text` only checks that a body is JSON (`IgnoredAny`, no tree); `json_value` parses
  once when the caller wants the tree.
- **Lifetime-minutes stores (`apply_lifetime_store_in`).** PlayStation, Xbox Live and EA app share one
  pipeline: `psn::plan` gains become sessions, the bucket's games and totals are written, the poll goes on
  the console log, games missing from a whole list leave the bucket, the log is reconciled, and the shared
  list is mirrored. The number of new sessions is the ones this pass wrote that are still there after the
  reconcile, so a gain the Remote Play merge took back is not reported (and a PlayStation gain merged away
  during an EA or Xbox pass never lowers that pass's count). On another Xbox or EA account the old
  account's bucket is emptied and mirrored (PlayStation clears its one bucket in `finish_psn_connect_as`).
- **Nintendo.** Each upstream number is clamped (a game-day at most 24 h, offsets within 18 h; a day with an
  impossible offset is skipped, not placed in UTC; dates 2000-2200) and date arithmetic is checked.
  `replace_old_session` finds the day's session by its stored start: unedited is replaced; edited, moved,
  moved to another game, split or deleted means the person owns the day, so nothing is added or removed
  and only the service's minutes are noted in `switch_play`.
- **Disconnect** takes `running(c)` (waits for that connector's sync in flight, not the others') before deleting the token and marking the row;
  `record_at` ignores a disconnected row.

### Connector refusals in the reader's language (2026-12-05)

The sign-in refusals the connect dialog quotes are whole catalogue sentences in `SIGN_IN_WHY` (Sony, Nintendo,
Microsoft, EA); `Failure::connect_sentence` translates those and keeps the old capitalised form for any other
reason. A waiting pass (`Failure::Waiting`, the PlayStation account question) and a Delete-all stop are worded in
the reader's language too. Raw detail from a refused Microsoft sign-in, a failed listener or a disconnect goes to
the log; the page gets a sentence. A store row's `last_error` is still a sentence in the language of the refresh
that wrote it; it is written again on every refresh.

## Console achievements (G4, `console_achievements.rs`, `moth-core/src/{console_achievements,psn_trophies}.rs`, 2026-11-14)

PlayStation trophies and per-title Xbox achievements land in `achievements.json` in the shape Steam's and
GOG's entries have (`unlocked`, `total`, `fetched_at`, `history`, `list: [{id, unlocked, percent, name,
description, unlocked_on}]`, plus `kind` for a trophy grade, `source`, `list_fetched_at`), so the card's
achievements tab shows them with no UI change: the bands come from `percent`, the share of players who
have it (PlayStation's `trophyEarnedRate`, Xbox's `rarity.currentPercentage`).

**Every endpoint below is unofficial and UNVERIFIED against a live account.** Tested with fixtures and a
local stub server only.

| | Call | Source relied on |
|---|---|---|
| Trophy set of a game | `GET https://m.np.playstation.com/api/trophy/v1/users/me/titles/trophyTitles?npTitleIds=A,B` (at most 5 ids) → `titles[{npTitleId, trophyTitles[{npCommunicationId, npServiceName, definedTrophies, earnedTrophies}]}]` | `psn-api` `getUserTrophiesForSpecificTitle` and its models |
| The account's sets and counts | `GET …/trophy/v1/users/me/trophyTitles?limit=800&offset=N` → `trophyTitles[]`, `nextOffset` | `psn-api` `getUserTitles` |
| Names, details, grades | `GET …/trophy/v1/npCommunicationIds/{id}/trophyGroups/all/trophies?npServiceName=` `trophy` (PS3, PS4, Vita) or `trophy2` (PS5) → `trophies[{trophyId, trophyType, trophyName, trophyDetail}]` | `psn-api` `getTitleTrophies` |
| Earned state | `GET …/trophy/v1/users/me/npCommunicationIds/{id}/trophyGroups/all/trophies?npServiceName=…` → `trophies[{trophyId, earned, earnedDateTime, trophyEarnedRate}]` | `psn-api` `getUserTrophiesEarnedForTitle` |
| Xbox list, Microsoft route | `GET https://achievements.xboxlive.com/users/xuid({xuid})/achievements?titleId=N&maxItems=1000[&continuationToken=]`, `x-xbl-contract-version: 2` → `achievements[{id, name, progressState, progression.timeUnlocked, description, lockedDescription, rarity.currentPercentage}]`, `pagingInfo.continuationToken` | xbox-webapi-python `get_achievements_xboxone_gameprogress` and its fixtures (which lack `rarity`; the field is read when present) |
| Xbox list, OpenXBL route | `GET https://xbl.io/api/v2/achievements/player/{xuid}/{titleId}` with the key (`xbox::TITLE_ACHIEVEMENTS`), later pages with `?continuationToken=` percent-encoded (`xbox::title_page_url`, so a token holding `+`, `/`, `=` or `&` is sent as given), the same answer passed through, possibly wrapped as `{"content": …}` | **Least sure.** OpenXBL's documentation could not be read from the build machine; the path is OpenXBL's "player achievements for a title" route as remembered. Nenad should check it with a real key (the other candidate is `/achievements/title/{titleId}`). |

- **PlayStation** runs at the end of a PlayStation sync (`unofficial_connectors::psn::psn_trophies`), with the
  access token that sync already holds, so it is behind the same switches (experimental on, PlayStation
  not turned off) and never makes a sign-in of its own. A game (`ps:<titleId>`) is linked to its trophy
  set once (`psn_set` on its entry); a game with no set is asked again after 30 days (`psn_set_checked`).
- **Xbox** runs after an OpenXBL library read (`xbox::fetch_title_lists`, from `update_key_store`) and after
  a Microsoft-route sync. `save_achievements` (the counts from the title list) now keeps a stored `list`
  instead of writing `list: []` each time.
- **Which titles** (`console_achievements::due`, pure): no list yet, unlocked count or known total moved
  since the stored list, or a list older than 30 days (fresh percentages); never twice on the same day.
- **Rate limits and back-off:** at most 15 titles a pass for PlayStation and Xbox Live, 10 for OpenXBL
  (free tier about 150 calls an hour), a third or half of a second apart; a 429 ends the pass, 401/403
  ends it, three failed titles in a row end it. Whatever was not reached is asked next sync (PlayStation
  every 12 hours with the connector; Xbox with each store or connector sync). A failure never fails the
  sync it rides on; it is logged as counts only. Nothing is written once Delete all has begun.

## Unreadable store answers (`store_unreadable.rs`, `moth-core/src/store_answer.rs`, 2026-11-23)

Steam, GOG, Epic and itch.io now treat an answer of an unknown shape the way the experimental
connectors treat `broken_in`: the Settings row says "Can't read the game list from <store>" with "Moth
needs an update." under Why?, the store is not asked again by this app version, and a newer version (or
a good sync) clears the mark.

- **Where the line is drawn** (`moth_core::store_answer`, pure, one parser per store, tested against the
  sample answers in `moth-core/testdata/{steam_owned_*,gog_library_page,epic_library_page,itch_owned_keys}.json`
  and `store_sign_in_page.html`): changed means a 2xx body that is not JSON, a game list that is missing
  or of another type, an empty GOG page before the last one GOG announced, or paging that hands back a
  page or cursor already read. Everything else stays an ordinary failed refresh: network errors and every
  non-2xx status (401/403 sign-in, 429 rate limit, 5xx) are decided by `error_for_status` before a body
  is read; a store's own JSON error object in a 2xx body (Epic `errorCode`, GOG `error`, itch.io `errors`)
  is `Unread::Refused`; a Steam profile with private game details is `SteamOwned::Private`.
- **Redirects are sign-in problems.** The GOG, Epic and Steam clients follow redirects, so an expired GOG
  session used to land on GOG's HTML sign-in page and fail as unreadable JSON. `fetch::library_body`
  compares the final address with the one asked; a different host or path fails with "… Sign in again if
  it keeps happening.", which `error_catalog::classify` reads as `store_login_expired`. Only a body from
  the address asked reaches the shape check.
- **Typed, not worded.** The parsers return `Unread`; `store_unreadable::from_answer` turns
  `Unread::Changed` into an `UnreadableAnswer` (the English `log_text` stays inside for the log) and a
  refusal into a plain error. Only the type marks the store. itch.io keeps its localized "couldn't read"
  sentence as the inner text.
- **Problem list and reports.** `sync::Run::record` records an unreadable store as the catalog kind
  `store_answer_changed` (title "Can't read the game list from <store>", cause "Moth needs an update.",
  fix "Send a report.", action Send a report, step `store_sync`), not through the text classifier, and a
  good sync marks it fixed. The report Worker opens an issue for it (`ISSUE_KINDS` in
  `worker/src/validate.js`; a moth-core test checks every catalog token is listed there).
- **Not covered:** GOG and Epic play time, achievements, wishlists and art keep their own failure
  handling; a later itch.io page of another shape still ends the read early as a partial read; the
  experimental connectors do not record a problem when they mark `broken_in`.

## Xbox with a Microsoft account (G5, `xbox_live.rs`, `connectors/xbox_live.rs`, `loopback.rs`, `moth-core/src/xbox_live.rs`, 2026-11-14)

A second Xbox route beside OpenXBL, the way Game Radar (MIT) and Playnite's Xbox library do it: sign in
with a Microsoft account in the browser and call Xbox Live directly. It is the experimental connector
`xboxlive` (`Connector::XboxLive`, row "Xbox", bucket `xboxlive:<xuid>`, secret `xboxlive_auth.json`,
off switch `connector_off_xboxlive`), so it shares the experimental switch, the per-connector off switch,
the failure kinds, the sign-in backoff, "Stopped working" and the 12-hour background sync. OpenXBL keeps
working unchanged; the two are independent.

**The client id.** `src-tauri/xbox_client_id.txt` holds the registered id (2026-11-25), so the route shows. Without an id the route is hidden; the registration was
done in Microsoft Entra, "Personal Microsoft accounts only", platform "Mobile and desktop
applications" with the redirect `http://localhost` (Microsoft ignores the port for localhost), public
client flows allowed. Put the Application (client) id in the file; `moth_core::xbox_live::client_id`
accepts only a GUID. With an id built in and experimental connectors shown, the unconnected Xbox row
offers "Sign in with Microsoft" beside Connect (the OpenXBL key), and the experimental group has an Xbox
row whose Connect says the same.

**Sign-in** (`browser_sign_in`, before any connector lock, so the browser can take its time without
holding up another sync or Delete all): PKCE and a one-shot listener on 127.0.0.1 (`loopback.rs`, shared
with Google Drive), redirect `http://localhost:<port>/`, authorize at
`login.microsoftonline.com/consumers/oauth2/v2.0/authorize` with `prompt=select_account`, scope
`XboxLive.signin offline_access`. That is Game Radar's scope for this Entra endpoint; the
`Xboxlive.signin Xboxlive.offline_access` form belongs to the older `login.live.com` endpoint
(xbox-webapi-python). The code is redeemed at `…/oauth2/v2.0/token`; the refresh token (rotated on each
renewal) is kept in the keychain as `{token, user_id: xuid}`. Disconnect deletes it and keeps the games and
sessions.

**Endpoints (all unofficial, UNVERIFIED against a live account):**

| Step | Call | Source relied on |
|---|---|---|
| Renew | `POST …/consumers/oauth2/v2.0/token` form `client_id, scope, grant_type=refresh_token, refresh_token` | Game Radar `XboxLiveAuth` |
| User token | `POST https://user.auth.xboxlive.com/user/authenticate`, contract 1, `{"RelyingParty":"http://auth.xboxlive.com","TokenType":"JWT","Properties":{"AuthMethod":"RPS","SiteName":"user.auth.xboxlive.com","RpsTicket":"d=<token>"}}` → `Token` | Game Radar, Playnite, xbox-webapi-python fixtures |
| XSTS | `POST https://xsts.auth.xboxlive.com/xsts/authorize`, contract 1, `{"RelyingParty":"http://xboxlive.com","TokenType":"JWT","Properties":{"UserTokens":[…],"SandboxId":"RETAIL"}}` → `Token`, `DisplayClaims.xui[0].{uhs, xid, gtg}`; a 401 carries `XErr` (2148916233 no Xbox profile, 2148916238 child account) | same |
| Titles | `GET https://titlehub.xboxlive.com/users/xuid({xuid})/titles/titlehistory/decoration/achievement,detail`, contract 2, `Authorization: XBL3.0 x=<uhs>;<xsts>` → `titles[{titleId, name, type, devices, titleHistory.lastTimePlayed, achievement}]` | Game Radar `XboxLiveClient`, Playnite, xbox-webapi-python `titlehub_titlehistory.json` |
| Minutes | `POST https://userstats.xboxlive.com/batch`, contract 2, `{"arrangebyfield":"xuid","xuids":[xuid],"stats":[{"name":"MinutesPlayed","titleid":id}…]}` (50 titles a call) → `statlistscollection[0].stats[{titleid, name, value}]` | Playnite's Xbox library (`GetUserStatsMinutesPlayed`, read by `titleid`); xbox-webapi-python's `get_stats_batch` sends one title with `groups` |

Apps (`type` other than `Game`) and games the Xbox PC app only saw launched from another store (every
device `Win32`, no achievements) are left out, as Game Radar does. A game without a `MinutesPlayed` stat is
listed with no total: kept, never credited.

**Sessions** follow PlayStation's rule exactly, with no second copy of it: each game becomes a
`psn::Title` with `category = XBOX_CATEGORY` (appid `xbox:<titleId>`, device "Xbox") and goes through
`psn::plan`. The first sighting is hours before Moth; a later gain becomes one session (source `xbox`)
ending at `lastTimePlayed`, no longer than the time since the last good sync plus 60 minutes; a lower total
records nothing until a second sync confirms it. Baselines live only on the console log, under
`console:xbox:<xuid>` (`psn_fold` reads them, `psn_facts` writes each poll), so a second device polling
the same account folds the same baselines and `console_events::reconcile` adds that device's gains
(basis `xboxlive:xbox:<xuid>:<appid>:<poll>`) without counting one twice. A different xuid on reconnect
is a different history and starts from its hours before Moth. Time left out by the cap is logged, not
offered as a question (PlayStation's `choice_cap` question is PlayStation-only for now).

**Tests.** `xbox_live/tests.rs` (stub server: connect, a gain becoming one session at the last-played
time, the rotated refresh token kept, the request bodies and headers, achievements once; an account
without an Xbox profile; refused and odd renewals; no client id built in), `moth-core` fixtures for every
answer (`xbox_live.rs`, `xbox.rs`, `psn_trophies.rs`, `console_achievements.rs`), the Xbox fold and
derivation (`events/tests.rs`), the settings row (`stores_tests.rs`) and the paste-free dialog
(`ExperimentalRows.test.tsx`).

**What Nenad must check with a real account:** that the Entra registration signs in with this scope; that
titlehub lists `lastTimePlayed` and `type`; that the userstats batch answers per `titleid` and how many
titles one call takes; that `rarity` comes back in the achievements answer; the OpenXBL per-title path.

## EA app (G9, `ea.rs`, `connectors/ea.rs`, `moth-core/src/ea.rs`, 2026-11-14)

The games an EA account owns and their play time. EA publishes no API; this is the experimental
connector `ea` (`Connector::Ea`, row "EA app", bucket `ea:<EA user id>`, secret `ea_auth.json`, off
switch `connector_off_ea`), so it shares the experimental switch, the per-connector off switch, the
failure kinds, the sign-in backoff, "Stopped working" and the 12-hour background sync. Games are
`ea:<game slug>` (root README, "Appid namespace"; `Store::Ea`, named "EA").

**Which route, and why.** Projects that read an EA account, newest first:

| Project | Sign-in | Library | Play time |
|---|---|---|---|
| Game Radar (Darvelize/game-radar, MIT, 2026-10) | the person pastes EA's token page (`ORIGIN_JS_SDK`), never saved | none (looks for played games among every EA slug from the public `gameSearch`) | GraphQL `me.recentGames(gameSlugs)`, `totalPlayTimeSeconds`, `lastSessionEndDate`; measured 2026-10-14: page 10 by default, 100 at most |
| Lutris `services/ea_app.py` (GPL, 2026-07) | webview login at ea.com; the kept cookies mint tokens on `accounts.ea.com/connect/auth?client_id=ORIGIN_JS_SDK&response_type=token&redirect_uri=nucleus:rest&prompt=none` | GraphQL `me.ownedGameProducts(...)`, paged by `next` | none |
| Jeshibu's Playnite EA library | webview login; token taken from ea.com's own GraphQL calls | persisted-query `getPreloadedOwnedGames` | persisted-query `GetGamePlayTimes` |
| Maxima (Rust EA launcher, 2026-01) | `JUNO_PC_CLIENT` code + refresh token, with a hardware-signed `pc_sign` and EA's desktop client secret | `getPreloadedOwnedGames.gql` | `GetGamePlayTimes.gql` |
| Playnite's old Origin plugin (removed 2025-10) | webview cookie + `ORIGIN_JS_SDK` | `api1.origin.com/ecommerce2/consolidatedentitlements/{pid}` | `api1.origin.com/atom/users/{pid}/games/{masterTitleId}/usage` (XML) |

Moth takes Game Radar's sign-in (the only one that needs neither a login webview nor posing as EA's own
desktop app) and Lutris's library query, with Game Radar's play-time query over the owned games' slugs.
The `api1.origin.com` routes are not used: Playnite dropped them.

**Sign-in and the token's life.** The person signs in on ea.com in their browser, presses "Open EA's
token page" (`open_connector_page`, which also opens PlayStation's page) and pastes the line it shows,
`{"access_token":"…","token_type":"Bearer","expires_in":"14399"}` (or the token alone).
`moth_core::ea::clean_token` reads it; a signed-out page (`{"error":"login_required",…}`) says to sign in
first. The token and its end (`expires_in` from the paste, when given) are kept in the keychain as
`{token, user_id, expires_at}`. **EA's token lasts about four hours and EA gives outside apps no refresh
token**, so refreshing (manual or the 12-hour background pass) works only while it lasts; after that a
sync sends nothing to EA, fails as a refused sign-in ("Sign in again to keep refreshing", with the usual
backoff), and the row's Reconnect opens the dialog for a fresh paste. The connect dialog says this before
anything is pasted. A reconnect to the same account keeps its baselines, so play while the token was dead
is still recorded as one gain.

**Endpoints (all unofficial, UNVERIFIED against a live account).** One endpoint,
`POST https://service-aggregation-layer.juno.ea.com/graphql`, `Authorization: Bearer <token>`, full
query text (no persisted-query hashes):

| Step | Query | Source relied on | Confidence |
|---|---|---|---|
| Account | `me { player { pd psd displayName } }`; `pd` is the account id (`psd` if `pd` is missing) | Lutris `get_identity`; Game Radar reads `psd` | medium |
| Library | `me { ownedGameProducts(locale: "DEFAULT", entitlementEnabled: true, storefronts: [EA], type: [DIGITAL_FULL_GAME, PACKAGED_FULL_GAME], platforms: [PC], paging: { limit: 100, next }) { next items { originOfferId product { name gameSlug baseItem { gameType title } } } } }` | Lutris `get_entitlements` (arguments), Maxima `getPreloadedOwnedGames.gql` (the `product` fields) | medium: each piece is in a maintained project, the combination is Moth's |
| Play time | `me { recentGames(gameSlugs: [...50 slugs], paging: { limit: 100 }) { items { gameSlug lastSessionEndDate totalPlayTimeSeconds } } }` | Game Radar `EaClient` (measured), Maxima `GetGamePlayTimes.gql` | medium-high |
| Token page | `https://accounts.ea.com/connect/auth?client_id=ORIGIN_JS_SDK&response_type=token&redirect_uri=nucleus:rest&prompt=none` (opened in the person's browser, never called by Moth) | Game Radar, Lutris, Playnite's Origin plugin | high |

**Reading the answers** (`moth_core::ea`). Library rows without a product or a usable slug are counted as
skipped (the list is then partial: nothing is removed); rows whose `baseItem.gameType` isn't `BASE_GAME`
(DLC, passes) are left out; several editions of one game share its slug and become one game. A play-time
answer that fills the whole page (100 items for 50 slugs) may have been cut, so its batch's totals are not
read. `1970-01-01T00:00:00.000Z` is EA's "never". A GraphQL answer with `errors` and no data is a refused
sign-in when its code or message says so (`UNAUTHENTICATED`, `unauthorized`), otherwise counted like a
404 (three in a row: "Stopped working · EA changed something"); data of an unknown shape is a change at
once; a 401/403 is a refused sign-in; a non-JSON 200 or a 5xx/429 is a bad day.

**Sessions** follow PlayStation's rule with no second copy of it: each owned game becomes a `psn::Title`
with `category = EA_CATEGORY` (appid `ea:<slug>`, device "PC") and goes through `psn::plan`. The first
sighting is hours before Moth; a later gain becomes one session (source `ea`) ending at
`lastSessionEndDate`, no longer than the time since the last good sync plus 60 minutes; a lower total
records nothing until a second sync confirms it. A game EA leaves out of a whole answer was never played
(0 minutes, so its first play after connecting is play with Moth), unless Moth already holds a positive
total for it: EA calls the list "recent games", and a game falling off it keeps its hours instead of
dropping to zero. Baselines live on the console log under `console:ea:<user id>` (`psn_fold`,
`psn_facts`); `console_events::reconcile` derives another device's gains (basis
`eaapp:ea:<user id>:<appid>:<poll>`) without counting one twice. Session events from EA carry
`Source::User` with `Precision::Derived`: a new `EaPoll` source would make older Moths refuse the event
until the schema is bumped (`moth-core/src/events/README.md`).

**Tests.** `moth-core/src/ea.rs` with fixtures in `moth-core/testdata/ea_*.json` (token page, signed-out
page, account, two library pages, play time, an unauthenticated and a validation error), the EA fold and
derivation (`events/tests.rs`), the row and copy (`unofficial.rs`); `ea/tests.rs` against a stub GraphQL
server (`stub_http::serve_posted`, routed by operation name): connect, a gain becoming one PC session at the
last-played time, the bearer header, a token past its end not sent, a signed-out paste, a refused token,
every failure kind, paging and removal only after a whole list, first play after connecting, a game
falling off the recent list, a cut play-time page, Delete all mid-read, the fold on the log; the dialog
(`ExperimentalRows.test.tsx`).

**What Nenad must check with a real account:**
- that the token page's token (`ORIGIN_JS_SDK`) is accepted by the GraphQL endpoint for all three queries
  (Game Radar confirms play time; Lutris confirms the library with the same kind of token);
- that `ownedGameProducts` takes these arguments as plain query text, whether it lists EA Play
  (subscription) games without an `ownershipMethods` argument, and that `product.gameSlug` is the slug
  `recentGames` answers to;
- what `me.player.pd` looks like (Moth keeps it as the account id and the bucket name);
- whether `recentGames` drops games not played for a while (Moth assumes it may);
- the real `expires_in` and whether an expired token answers 401 or a GraphQL error;
- whether a game bought on Steam or Epic and played through the EA app shows here (storefront `EA` only
  is asked, to avoid a second copy of a Steam game).

**Left for a decision:** a lasting sign-in (an in-app EA login window that keeps ea.com's cookie and mints
tokens with `prompt=none`, as Lutris does) would let background refresh work past four hours; the cookie
is a long-lived session secret, so it is not built. Play the watcher also records on this PC for a game
it knows under another appid is not merged with the EA sessions (the same as any second copy).

## Phone first run (`moth-core/src/first_run/phone.rs`, `app/src/screens/firstrun/Sync.tsx`, `PhoneGames.tsx`)

The phone takes four steps, the same on every phone: Sync, phone games, stores, profile (`steps_phone`). Pairing changes
what the steps show, not which there are. Desktop and the Deck keep Hello, Profile, Stores and the rest.

- **Ordinals.** `Step::Sync` is stored as 9 and `Step::PhoneGames` as 10, after Profile (8), so every saved run keeps its
  screen (Profile is 8 for the same reason). Both rank with Hello, ahead of Evenings, so entering them writes no default hours. `phone_resume` maps a saved
  step into the four-step run and never moves it back: Hello to Sync, Sources to Stores, Profile stays (the four-step
  run saves Profile under the same ordinal), and everything after Stores to Profile, where Finish is.
- **No Hours a week, Reveal or First three on the phone.** A paired phone gets the hours and the queue from the PC by
  sync. The phone's Finish sends no hours and no week start (`FinishArgs` `None`; `useFirstRun`'s `finish` with
  `given: null`): Rust decides inside the write, so the stored value stays when somebody chose one (here, on the paired
  device, or in an older build's one-array row) or when this run already set the hours, else 8 goes in as a seed, so a PC's
  chosen hours still win when they arrive later. The page never sends a value from a view that may be older than the
  sync, so a default can't be saved as a choice over hours that came in meanwhile. The queue starts empty. Skipping all
  four steps finishes first run.
- **Undo of Finish leaves another device's hours alone.** When `FirstRunDraft` takes the baseline (on the first
  screen), it also records, per column (`hours_per_week`, `week_start`), the log stamp of the set that holds it
  (`set_events::pref_holder`). At Finish, in the same write, `onboarding::undo_evenings` asks `set_events::pref_chosen_since`
  for the newest set another device made after that holder (wall time above 0, not reverted), and sets the undo entry's
  "before" for the column:
  - that set holds the column at Finish: the value at Finish, so Undo writes nothing and the other device's choice keeps
    its event (a phone that paired mid-run, or a view older than the sync);
  - such a set exists but the run replaced it: that set's value, so Undo takes the run's own Evenings answer back to the
    choice that came in during the run (a PC's 12 arriving, then 14 picked here: Undo gives 12);
  - none: the baseline, as on a device with nothing paired. Choices another device made before the baseline don't count,
    so a phone's old 6 does not stop Undo going back to 10 chosen later in this PC's Settings.

  An older build writes the whole one-array row (`pref:prefs:`) whenever it changes any of the eight scalars. Its sets
  are candidates beside the column's own, in log order, and its element for the column counts only when it differs from
  the baseline, so an old build that changed the sort order or the week start, carrying the hours along, does not turn
  off this part of Undo or stand in for a choice of hours. Which of the two keys holds the column is decided by the
  same rule the projection folds with (`set_events::legacy_holding`): the row holds a column when the column has no set
  of its own or the row is newer. `pref_holder` and the "holds" test of `pref_chosen_since` both read it. The fold compares
  only wall time and counter, while the log is ordered by device and sequence too, so on an equal (wall, counter) the
  column's own set holds it even when the old row's device sorts later; `pref_chosen_since` therefore skips a candidate
  from the other key that is not older than the holder, and Undo leaves the value the table shows. The fold itself is
  left as it is, so every device keeps showing the same winner. Before this, the Undo rule read the row only while the column had no set at all, so
  an old build's 9 that came in during a rerun on a phone with its own 6 was wiped back to 6.

  The baseline's hours, week start and holders are also kept in the local `install` table
  (`first_run_state::keep_baseline`, keyed by profile, tied to the run by its `started_at`) by the first step write of a
  run that has not finished (a stray step write after Finish keeps nothing, or a later Undo would go back to it), so a restart mid-run takes them back instead of a new baseline that already holds the run's own Evenings answer.
  Run setup again, Finish and Skip remove it. A key in `install` was picked over a column on `first_run_state` so the
  schema version does not move. The profile and picture part of the baseline stays in memory only: after a restart
  mid-run, Undo puts back the name and picture as they were at the restart.

  "Another device" means an owner outside `sync_peers::own_ids` (the current id and the pre-log owner). After
  `device_sync::take_new_id`, sets this install wrote under its old id read as another device's, so a run that spans the
  switch keeps its own Evenings answer through Undo. That is safe: the rule only ever keeps the value at Finish or puts
  back a set somebody chose, never a default over a choice, and never wipes one; the cost is only that Undo leaves the
  hours as picked in that rare run.

  This was picked over refreshing the baseline when a pairing settles: it is decided from the log in the same write as
  Finish, so it does not depend on which sync path (pairing pass, LAN, folder) brought the values or when; a refresh
  hook would have to run from all of them and would still miss values that land between that refresh and Finish.
  Values that land after Finish are already safe: `revert_prefs` blocks a row that no longer holds what Finish wrote.
- **Paired.** `FirstRunView.paired` comes from `sync_peers::roster`, plus devices paired a moment ago that have sent
  nothing yet (`sync_peers::waiting_peers`, with the name and the kind the device gave during pairing, kept as
  `peer_kind:<id>`; one paired before the kind was kept reads as a PC). `pick_peer` names a device heard from before
  one never heard from, so a PC paired a moment ago does not push aside a phone that already synced; then a PC or Deck
  before another phone, then the one heard from last; phone-to-phone pairing still works. The phase is paired (nothing yet), syncing
  (a pass runs and games are in) or done. Device sync reports no game total, so the syncing state shows the games so
  far without "/ total" and an indeterminate bar.
- **Stores by sync.** Credentials never sync, so a store counts as "Synced from" a device when it is not connected here
  and the library holds its games (`SourceIn.library_games`, Switch cards for Nintendo). Stores not connected yet say
  "Connect it on <device>" with no sign-in on the phone; consoles keep Connect, and synced consoles offer "Sign in
  here", so the phone reads them while the paired device (named in the line) is off. Copy names that device or says
  "your other device", never "PC", since the peer can be a Deck or a phone. The IsThereAnyDeal key does not sync, so Prices sits under "Not
  connected yet" when paired.
- **Profile.** `name_from` / `avatar_from` name the device whose set holds the profile row (`set_events::profile_writer`),
  as "Synced from <device>". It does not reuse "From {}": that key is the store-name tag, and cs, pl and sr translate it
  as "from the store".
  The step's seed and mark rules are the desktop Profile's, unchanged; on the phone it is the last step, so its
  primary reads Finish and Skip finishes too.
- **Pairing UI.** Pairing on step 1 no longer ends setup: the sheet's Done reloads the view and step 1 shows the paired
  state. "Scan its code instead" on the inline code (`Sync.tsx` `scanInstead`) waits for the shown code's cancel before
  the sheet opens its own session; the two commands run on separate threads, so a cancel that lands late would close
  the new session. On the phone the first step is Sync, so it offers no Back (`FirstRun.tsx` takes the first of the
  run's own steps, not Hello; a PhoneFlow test guards it).

The paired block says "Your library is here" only when it has games to count. A finished pass that brought none keeps the title "Paired with {device}" over the zero figures (2026-12-08).

## First run: Rust glue and API seam (`src-tauri/src/onboarding.rs`, `first_run_state.rs`, Phase 13c step 2)

The model above is pure; this layer reads the real library, keeps the resume row and writes the
answers. The old onboarding commands are gone; `replay_setup` is first run's.

- **Commands** (all registered in `lib.rs`; mutating ones check `Wiping` first, none logs a secret):
  `get_first_run_copy()` (Hello, Steam, Name, dots, landing toast), `get_first_run_view()`
  (builds `FirstRunInput` from `World` and calls `first_run::build`),
  `get_first_run_step()`, `set_first_run_step(step, hours_per_week?, week_start?)`,
  `save_first_run_profile(name, handle)`, `finish_first_run(picks, start_first, hours_per_week?, week_start?)`,
  `skip_first_run()`, `replay_setup()`. The shell reads `ShellPrefs.first_run_due` next to
  `onboarding_done`. Alternates for Swap are in the view, so there is no swap command.
- **Input** (`build_input`): one `CardIn` per merged identity (`World.groups`), skipping groups with a
  hidden copy and copies that are not games or are wishlist entries; `copies` is the number of counted
  copies; `store_hours` is the stores' lifetime minutes, `played_hours` the group's hours (never stacked
  with imported hours); length is the player's own target, else HowLongToBeat main; `installed_on` is the
  scan's first detection date. Taste hours come from `stats::genre_mix` over recorded sessions, and from
  the games' own hours when nothing is recorded yet (a fresh import has store hours only). Stores are
  Steam, GOG, Epic, Xbox and itch.io: not connected is `Idle`; connected and a sync running for that store
  or `all` is `Importing`; a failed last sync is `Failed` (no retry minutes: nothing schedules a retry, so
  the tile says "tries again soon"); a successful sync or any game is `Done`; connected and silent is
  `Importing`. `Waiting` (sign-in window open) is never produced. `lengths_pending` is true while any
  sync runs. A fresh run (no resume row, or `hours_set` off) shows 8h in the model, not the stored 4h.
- **Resume** is `first_run_state(uuid, step, hours_set, started_at, finished_at)` (an older `account` column is dropped on open, see "v20 migration" item 7; the stored step ordinal stays valid), an additive
  `CREATE TABLE IF NOT EXISTS` in `db.rs` (`ADDED_TABLES`), so an old database gets it on its next open.
  `step` is the `FirstRunStep` ordinal (`Step::BY_ORDINAL`: hello 0, stores 1, sources 2, evenings 3,
  lighting 4, reveal 5, first_three 6, starts_tonight 7, profile 8, steam_library 9); the page calls `set_first_run_step`
  on every screen it enters. Profile was added on 2026-12-05 as ordinal 8 rather than 1 so a run saved
  before it resumes on the same screen (an old run past Hello never sees Profile; a new one stores 8 and
  a reload, such as the one after a language change, comes back to it). Reaching Evenings (by flow
  place, so Profile does not count) with `hours_set` off writes the 8h default once; sending
  `hours_per_week` and `week_start` (Evenings confirmed) writes them and sets `hours_set`.
- **Due** is `!onboarding_done && (is_due(games, sessions) || a run is open)`. `is_due` alone is false
  for any library with games or sessions, so an upgrader whose flag is false still never sees first run;
  the open-run clause keeps first run on screen after a restart mid-run, when the import has filled the
  library. A run is open when the row exists and `finished_at` is empty. `replay_setup` clears the flag,
  opens a row at Hello with `hours_set` on (the person's hours are not reset) and touches no data.
- **Profile** (step 2, "Set up your profile", `Profile.tsx`): no command of its own. The field is
  labelled "Display name", as in Settings > Profile (Nenad, 2026-12-05, over "Nickname"), and is saved on
  Continue with `set_display_name` (Settings' rules: 1 to 40 characters, `ProfileCopy.name_max`; the
  refusal "Use 1 to {} characters for your display name." comes from `profile::check_name` in the
  app's language); the picture uses `choose_avatar` / `clear_avatar` and takes
  effect at once, as in Settings, Android included (the dialog plugin hands back a `content://` URI
  that `read_picked_file` reads through the fs plugin). Both are recorded in the synced `profile` list
  (see "Synced profile"), so the screen's sync note is true. The page passes `first_run: true`, so both
  go in as seeds (`set_events::record_profile_seed`, the same wall-time-0 sets the first-run weekly hours
  use): a name or picture somebody chose on a device synced later wins over them, even when the person
  typed one on a fresh device before pairing. When a value the step did not put there holds the row (the person saw
  it prefilled and changed it), the change is an ordinary edit, marked as the step's own so Remove or Undo takes it
  back. Edits in Settings > Profile stay ordinary
  edits, newest wins. Skip for now saves no name; a picture already picked on the step was written at
  once and stays as a seed; a removal there follows "What the Profile step records" (Synced profile). A device that skipped without picking holds no profile rows
  and cannot overwrite another device's name or picture
  (`device_sync::adversarial_tests::profile::a_device_that_skipped_its_profile_step_...`). Continue,
  Enter and the pad's Next share one in-flight guard with Skip and the picture and language actions, so
  a double press saves once and moves once; the guard is let go a tick after the step hands over (`leave`), so a
  step that stayed put would not leave Continue and Skip dead. Pairing from Hello ends setup (and clears the draft)
  when the pairing dialog closes on Paired: `PairFlow`'s `take(null)` reads the step before it forgets it. The page reads the Settings view again on every shell
  revision (a sync merge emits `data-changed`), so a name or picture that arrives from another device
  while the step is open replaces what is shown unless the person already typed over it; the field then
  holds the value they saw. A sync landing between that refresh and the press of Continue can still turn
  the typed name into an ordinary edit over the synced one; the window is a single round trip and the
  person sees their own typed name win, so it is left as is. The language
  button opens the Settings language list and sets `language` the same way (`set_setting`, then a
  reload); a typed name waits in `sessionStorage` (`profileDraft.ts`) across that reload. The draft is
  cleared by Continue, Skip for now, Skip setup, a pairing (which skips first run) and Finish; Back keeps
  it, since the run goes on and a return to Profile should show what was typed. When the device's language
  is one Moth has and differs from the current one, a strip offers it in that language:
  `FirstRunCopy.device_languages` holds one line and button per language, each catalogue naming its
  own language under the keys "Your device is set to English." and "Use English". `deviceCode` maps the
  device locale through `Intl.Locale` (`no` to `nb`, the old `iw`/`in` to `he`/`id`) and gives no offer
  when Moth's catalogue is written in another script: Moth's `zh` is Simplified, so zh-TW, zh-HK, zh-MO
  and any `zh-Hant` device see no strip. pt-PT is offered Moth's Brazilian `pt` and a Cyrillic `sr`
  device Moth's Latin `sr`, since both read them. The default stays English; nothing switches by itself.
  An empty name field takes the page's direction (`dir` is unset), so the Arabic and Hebrew placeholders
  read right to left; once something is typed the field is `dir="auto"`, so a Latin name stays left to right.
  On a phone, "Start on this phone instead" goes through the usage-access screens to Profile; their end
  clears the recording flag, so Back from Profile returns to Hello, not to the usage-access screen.
- **Undo of a finished setup** takes back the values this run's Profile step wrote, seeds and marked edits alike
  (`session_events::own_live_step_values_of`, a `Reverted` event for each), never by recording an empty seed:
  seeds all carry wall time 0, so a new empty one would win or lose against another device's seed by device id and
  could wipe that device's name or picture. After the retraction the table follows the log
  (`set_events::project_profile_row`): what held the row before the step stands (another device's seed or chosen
  value, or this device's own value from before the run), and so does a value chosen in Settings after Finish, on
  this device or another. With nothing left the row stays empty (the picture row is dropped, so nothing looks like a
  chosen removal); only a value the Undo puts back that the log never held is recorded, as a seed. The same path
  covers a sync that landed between Finish and Undo. The restored picture file is put in place at once
  (`avatar::materialize_in`). See "What the Profile step records" (Synced profile). Test:
  `device_sync::adversarial_tests::profile::undoing_a_setup_never_wipes_the_profile_another_device_seeded_whichever_device_id_is_larger`
  (both device-id orderings, with and without a sync before the Undo). The page's guard release after `leave` is a
  timer that is cleared when Profile unmounts. Changing the language rebuilds the tray menu and tooltip at once
  (`settings::set_setting_now`), not on the next recording state change.
- **Downgrades.** A build from before Profile clamps a stored step 8 to its `MAX_STEP` 7
  (`first_run_state.rs`), so a run paused on Profile resumes on the last screen (Starts tonight or First
  three) after a downgrade. Nothing else changes: there is no schema change, and upgrading again is safe.
  A build from before the Steam library step clamps its 11 to 8 the same way, so a run paused there resumes on Profile.
- **Finish** (`finish_first_run`): validates (at most 3 picks, no repeats, each exists in the library,
  hours 2 to 80, week start `monday` or `sunday`, `start_first` needs a pick), then in one transaction
  puts the picks at the front of Up next (`tonight::queue_add` per pick, anything already queued stays
  behind), sets hours and week start, `onboarding_done` and the row's `finished_at`. One undo entry
  (`UndoEntry::Many`: Prefs, Identity, Avatar, FirstRun) puts back Up next, hours and week start, the
  display name and handle, the picture and `onboarding_done = false`, and reopens the row, so the app
  returns to first run even though the library now has games. The identity, picture and original
  hours come from a baseline kept in memory (`FirstRunDraft`) by the first first-run call of the run
  (view, step or profile), so they predate anything chosen on a later screen; replay and finish clear
  it. The hours and week start part is also kept on disk, so it outlives a restart mid-run (see "Undo of Finish
  leaves another device's hours alone"). Stores and imported games are not part of Undo. `start_first` runs the same code as Tonight's
  Play (`commands::start_play`: open the launcher URL, else a timer for the first pick, which becomes the
  live game); a failed launch is reported in `play_error` and does not undo the setup. Undo does not stop
  a game that was launched.
- **Skip** (`skip_first_run`): `onboarding_done` on, 8h written only if the person never chose hours, no
  picks, row finished. No undo.
- **Backups and wipes**: `first_run_state` is left out of the JSON backup (it is where a screen was,
  not data; restoring a backup must not reopen first run). The safety copy made by Delete account and
  data is a `VACUUM INTO` of the whole database, so it holds the row. Delete all removes the database
  file, so the next open starts with an empty table and an empty library: first run is due again.


### Hardware-test round, 2026-10-28 (decided by Nenad)

- First-run defaults the person did not choose (hours at 8 and the week starting Monday, left alone through the Evenings step, skip or finish) go through `repo::save_prefs_unchosen` (`onboarding::save_first_run_prefs`): the scalar settings (hours per week and week start; the other defaults are always seeds) are recorded as seeds (wall time 0) only while no chosen value holds the key, so an established device wins when the two pair. Once a chosen row exists (own or received) every first-run save is a real write, `onboarding_done` included, and the default-hours fill-in at Evenings or Skip leaves the received hours as they are. The first-run screen refreshes its stepper from the view until the person touches it. `set_events::prefs_chosen` (a chosen hours or week-start row, own or old combined) tells `input_from` to show received hours. This updates A01/A02: the seed rule now covers first run itself, not only the empty table. Undo of a setup follows the same rule: `set_events::revert_prefs` puts hours or week start back to a fresh profile's value as a seed while no chosen row remains, so an Undo cannot make that default beat another device's real value.
- The env warning covers `moth_core::proton::CODE_RUNNING_NAMES` plus any `LD_*` / `PYTHON*` name.
- Backup carries `game_identity` and `ignored_processes`; restore skips known loops, existing links and bad keys, and one undo covers both.
- Disconnecting Steam moves gog:/epic: rows to the `cloud` bucket (`release_cloud_games`); linking adopts them back; saving a key in a Settings dialog starts a sync (the inline key field on the Steam row only refreshes); switching to another SteamID moves the cloud games with it.
- Launch edges: detect games off starts a timer that ends when the PC sleeps, like a cloud timer (`commands::play::timer_action`; a timer for a game no watcher can see keeps running); Play after Stop and save lifts the exit block (for a program Moth started, or through `Action::Unblock` for a store URL); a second Play while the program is still starting or umu downloads says it is running; sleeping while paused blocks the game until it exits.

## First run: the screens after the Steam and Name steps (Phase 13c step 4)

`app/src/screens/firstrun/{Stores,Evenings,Lighting,Reveal,FirstThree,NoStores}.tsx`, styled by `styles/firstrun-b.css`.

- **Stores** opens the same connect flows as Settings (`SteamDialog`, `ApiKeyDialog`, `LoginWindowFlow`, `CodeDialog`). The view's tiles carry no flow, so a tap reads the matching `StoreRow` from `getSettingsView`. A tile whose sign-in window is open reads as waiting from that flow's own words (Rust never sends `waiting`). A store that connects starts one background `syncLibrary("all")` through `useFirstRun.connected`; a tile that is `importing` with no sync running starts it too (a resumed run). Continue never waits for the import. The field counter is `StoresView.field` (`field_line`), so the live sentence is Rust's.
- **Evenings** keeps no arithmetic: every step calls `get_first_run_evenings(hours, week_start)` (pure, validated, writes nothing) for the worked example and the stepper limits, and Continue/Skip send hours and week start through `set_first_run_step`. `EveningsView.default_hours` is what Skip sends. The fixture serves `evenings.json` (every hours 2 to 80, generated).
- **Lighting** takes brightness from the view (`CoverLight`, never below .62; unstarted covers also lose colour) and paints the field with a stable hash scatter so lit and dim mix; the most played game (first cover with hours) is the one lit element with the one swarm behind it. Counters come from Rust already cut (`first_run::Counter`: `text` for the accessible name, `count`, `number`, `separator`, `unit`, `label`): when the translated line starts with its number, `count` is that number and `label` the words after it, so a space- or dot-grouped number ("1 250", "1.250") is never split; the hours line keeps the language's own unit with the number (the `{} h` suffix, " Std.", " س", " 時間" before the next kana; else one short word after a single space, Polish " h" where its `{} h` is " godz." and Hungarian " óra" where it is " ó"; else letters glued to it, "h"). A line whose number sits mid-sentence (Korean, Turkish, Vietnamese, Chinese) has no `count` and shows whole. The number counts up through `CountUp` with `live`, which carries on from the number shown when an import moves it; on the way it is grouped with Rust's `separator` (`Count.grouped`, the same threes as `i18n::group`) and it lands on Rust's `number` text, never the browser's `Intl` (whose CLDR rules leave "1250" ungrouped in Spanish, Hungarian, Polish and others and use other spaces). `cases.rs` checks every language splits its three counters into a grouped number, a short unit and words. On TV the foot (counters, store chips, buttons) sits above the controller prompt bar (`bottom: --tv-bar-h + --tv-vsafe`). `StoreProgress.label` and `CoverLight.hours_label` are Rust's. A tiny library draws a shelf instead of a field.
- **The wall** (`CoverWall`, 2026-12-04, approved mock): cover width is `clamp(92, sqrt(W*H/(n*2.05)), n < 30 ? 250 : min(220, height / 4.4))` px with W = 1.3 x window width and H = 1.35 x window height, gap 0.17 and height 1.5 of the width (`fieldLayout.wallLayout`, recomputed on resize). Below 30 covers it is a centred grid (rows = round(1.15 x height / (width x 1.755))); from 30 up it is the tilted field from the top-left: the grid turns -7 degrees about the window's middle height (`origin`, an inline `transform-origin`) and its top is placed so the top edge crosses the window's left side 60px above it, so a grid of 260 covers several screens tall starts where a 60-cover one does (it used to be centred vertically and turned about its own middle, which put the top rows, and the hero, far above the screen). `wallView` computes where each slot lands on the screen (`wallSlotAt`, mirrored columns in right-to-left): a small wall puts the hero at 0.45 n; a big one in the slot nearest a third of the way across (two thirds right-to-left) and about two and a half rows down (30-45% of the height) among the slots that stay clear all through the drift. Clear (`sweptBox`, 2026-12-04 review round 4) means the whole box the tilted cover covers from the drift's start to its end (0.9 x 0.5 cover widths left and up, in both directions of writing, since `translate` is physical) stays 16px inside the window, the slot's centre stays in the half-lit part of the mask at both ends of the drift (normalised distance 0.6 from the mask's centre, 62% 42% or 38% 42% right-to-left) and the box stays 16px clear of the text over the wall: the title with the import bar (`.fr-lhead`), the counters, the store chips (`.fr-sprogress`) and the buttons (`.fr-lactions`). Lighting measures those four on the page (`useBoxesOver`, a ResizeObserver, scaled by the frame's own box so a zoomed TV page reads in page pixels) and passes them to `wallView`; on a short page (1280x720, 1280x600, a TV at text size 1, which is 1280x720 page pixels at any width from 1,920) the old "third of the way across" slot slid under the title during the drift. With no clear slot it takes the slot in the window the text covers least (`shown` is then "covered no more than that"), counting the store chips at a quarter of their area (`Box.weight`, `CHIP_WEIGHT` in Lighting), so a crowded hero passes under the chips rather than the title, the counters or the buttons; only then the nearest slot. The 4.4 height cap keeps a big wall's covers small enough on a short window for the hero's drift to fit between the title and the counters; the known cases without a clear slot (`CROWDED` in the test, re-measured 2026-12-04 after the compact foot) are 30 and 35 covers on 1280x600, where the rows fall either side of the free band, and every wall on an 800x360 page left-to-right, where the band between the title and the foot (138px) is shorter than one cover's drift; there the test holds the hero in the window, off the title, and over the counters and buttons no more than over the chips. `placeStable` keeps every placed cover in its slot as the view reloads: new covers go after the placed ones in the same hash order, so only the hero's light moves. A hero whose slot is not shown (a most played game arriving after the wall is full, or a slot that left the screen as the covers shrank) trades places with the cover at the hero slot, so it is always in view. `fieldLayout.test.ts` checks the hero against the text boxes measured in Chromium for 30, 35, 60, 300 and 1,250 covers at 1440x900, 1280x720, 1280x600, 1024x640, 960x600, 1366x768 and 1280x720 at text size 1.25, a TV (1920x1080 at zoom 1.5), 412x915, 915x412, 800x360 and 2560x1080, both directions, that every other shown slot is clear too, and that each measured box lies inside the window and off the title; without measured boxes it checks 1440x900, 412x915 and desktop 1920x1080. The title and the foot take their layout from the page's own pixels (`fieldLayout.lightingFit`, set as `data-fit` on `.fr-lhead` and `.fr-lfoot` from `useWindowSize`), not from media queries, which see the window before `--ui-zoom`: from 1,240px wide and over 520px high the full desktop foot (96px insets, 72px gaps, about 1,140px wide); a page up to 520px high or under 1,240px wide is `compact`, which pulls the title and the foot in to 24px edges and keeps the foot one row with the phone's 34px counters, so the chips and buttons stay in the window and the hero fits beside the title (before 2026-12-04 a page 901 to about 1,230px wide, or 1366x768 and 1280x720 at text size 1.25, pushed the chips and the primary button off the right edge); a page up to 900px wide and taller is `narrow`, the phone's stacked foot. That page-size rule is only the widest layout allowed: `useFootFit` (2026-12-04 review round 6) then measures the drawn foot (how far each of its parts, the counters and the side, reaches past the foot's `clientWidth` by layout offsets, `offsetLeft + offsetWidth`, not `scrollWidth`, so a focused button's TV scale is no spill; read again by a ResizeObserver on the foot, the counters, each number and the side) and steps the full foot down to `compact`, and a compact one on a page over 520px high down to `narrow`, while the page is narrower than the width that layout's content was seen to need (`grownNeed`, kept per page language). The need only grows, so a layout given up comes back only once the page is wider than its content and the choice never flips back and forth. Round 7 (2026-12-04): each number cell in the foot is sized by its final text from the first commit (`data-final` on `.fr-counter-n`, drawn hidden by `::after` in the same grid cell as the counting number), so the first measure already sees the counters' full width and the foot no longer paints the full layout for a few frames before dropping to compact while the count-up starts from 0. A width learnt while `document.fonts` was still loading (a fallback font, often wider) is forgotten once, on `loadingdone` or `fonts.ready`, and the foot is measured again with the real fonts, so a slow font load no longer leaves a language on the compact row it does not need. Measured in Chromium, English keeps the full foot from 1,240px, German needs about 1,400px, Hungarian 1,390, Russian 1,310, Arabic 1,280, Finnish 1,280 and Japanese 1,270; below that they get the compact row instead of a counter number broken from its unit or the side pushed past the edge. In right-to-left pages the foot's numbers sit at the start (right) edge of their cell, a proper mirror: `.fr-counter-n` is a grid there, and the `[dir="rtl"] ... { unicode-bidi: plaintext }` rule in `components.css` applies to the grid box, not to the counting number inside it, so the number is no longer pushed to the left edge (accepted in review round 8, 2026-12-04). Each counter's number and unit (`.fr-counter-n`) never wrap (`white-space: nowrap`); the label under it wraps instead. A Steam Deck (1280x800 at zoom 1.13, 1133x708 page pixels) and a TV at text size 1.25 or 1.5 (1024x576 and 853x480 page pixels) use the compact row too: on a TV (`data-tv`, the Deck included) its numbers, and the stacked foot's, draw at least 48 real pixels and never below the compact 34 page pixels (`max(34px, calc(48px / var(--ui-zoom, 1)))`: 48 on a Deck, where the compact 34px used to override the TV's 56px and drew 38, and still 64 and 76 at TV text size 1.25 and 1.5) and compact labels may run to 13em instead of 190px, so 24px TV text keeps to two lines. The foot's buttons are 44px tall in the compact and narrow layouts (`.fr-lfoot:is([data-fit="narrow"], [data-fit="compact"]) .btn`, keyed on the layout, no longer on a 900px window media query). Right-to-left mirrors the side fade (`::after`, 270deg) and the mask (38% 42%). The window size is divided by `--ui-zoom` first, so a zoomed page (TV, larger text) keeps the covers' size and the centring. Each cover keeps its generated placeholder (dimmed, `saturate(0.4)`) until the real file has loaded, then develops in (`frDevelop`, 1.1 s) under a one-off amber sweep (`frSweep`); the wall drifts (`frDrift`, 70 s, alternate). Reduced motion (OS or `data-motion="reduce"`) and the lite tier stop the drift and the sweep and show the cover at once. The import bar's reading band slides with `translate` (`frSlide`, mirrored under `dir="rtl"`), not by moving its edge; reduced motion and the lite tier both stop the band and the shimmer (a still 35% track). The wall reloads the view on each `covers-progress` tick and on the end-of-fill cover-map refresh while Lighting is open (`useFirstRun`); a cover that developed keeps showing when its address changes (Steam CDN to the stored file) and only its picture swaps.
- **Import bar** (`ImportBar`, `FirstRunImportBar` from `first_run::import_bar`): `reading` while a store is importing (no total: a sliding band, the label names the stores that are not idle or failed), `covers` while the cover fill runs and some games have no stored cover ("Storing covers · 22 of 60", the count set apart from `label_parts`, a percent, a filling bar with a shimmer), `done` otherwise. Done says "All 60 games and covers are in" with 100% when every game has a stored cover, "All 60 games are in" with no percent when the fill stopped short (offline, or no cover exists), and the title turns to "Your library is ready". `CardIn.cover_stored` is any member of the game having a file in the art index; `FirstRunInput.covers_filling` is `covers::filling()`. The bar is as wide as the title (`.fr-lhead` is `max-content`, the bar `width: 0; min-width: 100%`); `role="progressbar"` has values only once the total is known. Not shown for a tiny library.
- **Step count and lamp** (2026-12-04, approved "loading design v2"): `Dots` (`parts.tsx`) shows `FirstRunStepDots.label` ("Step 3 of 6", the screen's dot counted from one of the six) beside the dashes, and under them the small lamp (`Lamp.tsx`, `FirstRunView.lamp` from `first_run::lamp`) on Evenings, First three and the nothing-came-in screen: not on Hello (no store is connected yet), Stores or Lighting (their own import progress) or the reveal (its swarm is the screen's one moth effect). The lamp is a 46px `MarkProgress` with the head's numbers set apart (`Lamp.head`: text at even places, numbers at odd ones, cut at marker characters so every language keeps its own word order) and one line. The reading and covers heads come from `first_run::progress_line`, which the loading pages also show: `moth_core::sync::ImportLines` keeps each store's games for one sync run and fills `SyncProgress.line` as `sync.rs` emits each `sync-progress` event, in the person's language (read once when the sync starts). Its states, most urgent first: `failed` (any store `Failed`: "Epic import stopped", the store's `failed_note`, a grey mark and Try again, which runs `retry_scope`: the store's id, or `all` for several), `reading` ("412 games read from Steam", the sum of the answering stores' counts, "Still reading. Covers come next."; before the first game it is the import bar's "Reading your games from ..."), `covers` ("180 / 412 covers stored", the mark lit to that share, a ticked "412 games read from Steam") and `done` ("412 games ready", "Covers stored. From Steam and GOG", or "From ..." when the fill stopped short). `done` only shows when this first run saw the import running (`useFirstRun` keeps that), so a run whose import ended before it opened gets no lamp. While a lamp is up the view reloads on each cover-map refresh as on Lighting.
- **Reveal**: the foil edge is a plain gradient layer showing around an opaque card (no `mask-composite`, see `docs/PERFORMANCE.md`, Year card border flicker). Save as image opens the share panel (steps 5 and 6).
- **First three**: `FirstRunPick.alternates` are now full `FirstRunCandidate`s (name, time, source line, reason), so Swap cycles locally and asks nothing. A game the same alternate list shares with another slot is skipped, so the picks sent to `finish_first_run` never repeat. The plan line was written for the original three and is hidden after a Swap.
- **No stores** (`starts_tonight`): `NoStoresView` gained `connect_label` and `slot_label`; the action opens the ordinary add dialog.
- **Name step**: `check_first_run_profile(name, handle)` is the same `first_run::check_profile` as save, writes nothing; the page calls it 300 ms after typing stops and shows errors only for fields the person edited. `ProfileStepCopy` gained `choose_label`, `remove_label`, `suggest_label`.
- **Prompts**: `shell/firstRunGate` holds the arrivals and fill-hours questions while first run is on screen and they ask again when it ends. After first run finishes, each data change asks `get_shell_prefs` whether it is due again, so Undo on the landing toast reopens it at the step Rust restored.

## Steam sign-in (v22 Phase D1, `steam_login_window.rs`, `steam_public_fetch.rs`, `steam_setup.rs`)

### Switched off (Nenad 2026-11-25): `STEAM_WINDOW_SHIPPED = false`, the key is the only way

> **2026-12-03 update (Nenad): the profile name is back, the window and the QR stay off.** A Steam Web API key needs Steam Guard on the phone, and finding it takes many steps, which blocked a first-run install on Windows. Nenad reversed the key-only rule for the profile-name route only. The new switch is `moth_core::steam_openid::STEAM_PROFILE_SHIPPED` (`true`; a compile-time test asserts it). It governs everything the paragraphs below tie to "keyless Steam": `steam_setup::keyless_steam_id` and `needs_key`, `SyncEnv::keyless_steam`, `steam_login_window::resolve_if_shipped` (`steam_connect_profile`), and the connect flow Settings and first run offer (`ConnectFlow::SteamProfile`, `steam_fallback.profile`). `STEAM_WINDOW_SHIPPED` and `STEAM_QR_SHIPPED` stay `false`, so no Steam sign-in page and no QR code appear, and the profile route sends no openid request: `steam_connect_profile` only reads the public `steamcommunity.com` profile (`xml=1`). Steam's tile and Settings row offer the profile name first and "Use a key instead"; the key dialog adds a five-step guide and the Steam Guard line, and offers the profile name back. Play time shows only where the profile shares it, so no label claims the hours are complete. A Steam linked by profile name counts as connected again; the "A Steam linked without a key" paragraph below describes the state with `STEAM_PROFILE_SHIPPED = false`, which the sync and first-run tests still cover through the `sync_with(..., false)` helper.

> **2026-12-03, later: one Steam dialog with two ways (approved design).** First run's Steam tile, Settings › Stores (Connect, Change key) and Reconnect all open `SteamDialog`. With the profile route on, it starts with a choice of two cards, "Profile name" (tag "Easiest") and "Steam key", as buttons with `role="radio"` so the D-pad stops on them and A picks one; `profileFirst` picks the profile name, otherwise the key. With the route off (`SteamDialogCopy.profile` is `None`) there is no choice, only the key form. "Use a key instead" and "Use a profile name instead" are gone from the dialog (the choice replaces them); the Steam window's own "Use a key instead" stays. The key form shows the Steam Guard line as a callout, then four numbered steps with the key page as read-only text to copy inside step 1 (Moth never opens it), then the key field, the SteamID field and the saved line when connected. `KeyDialogView` is now only the itch.io and Xbox dialog. Rust decides the dialog's state (`connect_copy::steam_state`, from the stored Steam sync error and `needs_key`, never from words on the page): `steam_public::PRIVATE_ERROR` fills `SteamProfileCopy.private` with first run's box (`first_run::sources::steam_private`), which sits above the profile form. (Revised 2026-12-04 after review: the box no longer replaces the form, so a different name can still be typed; "Try again" starts a Steam refresh through `useSync`, stays disabled while any refresh runs, and when it ends the dialog reads `get_steam_setup` again: once Steam can see the games (no `private` box in the answer) the dialog closes, since nothing is left to do in it; while the profile is still private it stays open with the box.) An expired sign-in (`connector_state::login_expired`) or a Steam that needs a key sets `SteamDialogCopy.why`, one line at the top, and the title "Reconnect Steam". Each state and route has one translated line ("Steam stopped accepting the saved key. Pick a way to connect again.", "... Add a key to connect again.", and the same two for a Steam that needs a key), never two sentences joined in code, and while `why` is set there is no saved "connected with key" line. With the profile route off the dialog shows `SteamDialogCopy.intro` above the key form. `steam_setup::read_setup` passes both in. The dev fixture shows the two states with `?scene=steam-private` and `?scene=steam-reconnect`.

> **2026-12-05 (Nenad): the profile name is off again for 0.1.1.** Steam's games list (`/profiles/<id>/games?xml=1`) now redirects a signed-out request to `/login/`, so the public-profile read could no longer see anyone's games and Moth told every user their profile was private. `STEAM_PROFILE_SHIPPED` is `false` (the compile-time tests in `moth_core::steam_openid`, `settings_view::stores_tests`, `onboarding::first_run_tests` and `steam_login_window` assert it). The profile route did not ship in a public release (it was added after the `v0.1.0` tag), so only the `v0.1.0-test1/2` test builds and later dev builds can hold a keyless link. Its code stays, dormant: `steam_connect_profile` refuses with the key intro and sends no request, and the dialog's two ways, its profile form and its private box are reached only through `connect_copy::steam_dialog_with(.., true)`, which the moth-core tests and the `steam-setup-private` / `steam-setup-profile` dev fixtures use. What a person sees now: first run's Steam tile reads "Your library and play time, read with a Steam Web API key"; Connect (first run and Settings › Stores) opens the key dialog only: the intro, the Steam Guard line without the profile-name escape ("Steam only gives a key to accounts with Steam Guard on the phone."), the four steps, the key and SteamID fields, and "Where do I find this?" under the SteamID field, which opens Steam's help page on finding a SteamID (`SteamDialogCopy.find_link` / `find_url`). The connected row's key field has no "Optional" tag, and its hint says the key is what reads the library. A keyless link reads as the "A Steam linked without a key" paragraph below says: "Needs a Web API key" with Connect, which opens "Reconnect Steam" with "Steam needs a Web API key now. Add a key to connect again." and the linked SteamID filled in (`steam_setup` test `a_steam_linked_by_profile_without_a_key_opens_reconnect_with_its_steam_id_filled_in`, vitest `SteamQr.test.tsx`). No migration: the marker is what makes the row say "Needs a Web API key" instead of "Not connected". A helper that turns a profile name into a SteamID (without linking anything) is proposed and waits for design approval.


After the QR sign-in was switched off (next section), Settings and first run opened the Steam window instead. That window shows Steam's own sign-in page, which offers "Sign in with QR" too, and the owner's account had just been locked as "hacked" after a sign-in from Moth. The owner decided that Moth shows no Steam sign-in page and no QR code anywhere: the Web API key is the only way to connect Steam on a desktop and in first run. Moth reads the library with the key and never signs in. The window code and its tests stay, behind one constant.

- **The switch.** `moth_core::steam_openid::STEAM_WINDOW_SHIPPED`, a `const bool` like `STEAM_QR_SHIPPED`, so the window's tests still compile and run against the local stub. It is `false`; `the_steam_window_is_off_so_the_key_is_the_only_way_to_connect_steam` asserts it at compile time.
- **What it closes.** `steam_login_start` refuses with the "Moth doesn't sign in to your Steam account" sentence before any window is made (`start_if_shipped`; the window-building closure is never called). `steam_connect_profile` refuses with the key dialog's first sentence before any lookup (`resolve_if_shipped`). Steam is never asked to confirm a sign-in: `confirm` goes through `verify_if_shipped`, and `verify` itself, the only builder of a `check_authentication` request, returns before building a client outside tests. The GOG and Epic sign-in windows no longer load `steamcommunity.com` ("Continue with Steam"; `login_window::STEAM_SIGN_IN` counts only with the switch on), so no Moth window shows Steam's sign-in page or its QR code; a click on GOG's or Epic's Steam button is blocked like any other host off the list. The key page (`steamcommunity.com/dev/apikey`) is still offered as an address to copy and by "Get a key from Steam", which opens the system browser, not a Moth window.
- **A Steam linked without a key.** (This holds with `STEAM_PROFILE_SHIPPED = false`, the state since 2026-12-05; from 2026-12-03 to 2026-12-05 the switch was on and such a Steam was connected and read from its public profile.) A Steam connected earlier by the window or a profile name has the `steam_profile` marker, a linked SteamID and no key. With the switch off it is not a connection (`steam_setup::keyless_steam_id` is none, so `settings::connections` says not connected) and a sync does not read its public profile (`SyncEnv::keyless_steam` is the switch); nothing is recorded for it. The link, the marker and the games stay. Settings reads the row as "Needs a Web API key" with Connect, never as a failure (a sync error left from before is not shown: `stores::cloud_line`, `Connections::steam_needs_key`, and first run's `source_in` drops it the same way). Connect opens the key dialog with the linked SteamID already filled in; saving a key connects it as any key does. A Steam that has a key keeps working whatever else it was linked by, and Disconnect still removes the marker.
- **Pages.** `settings_view::STEAM_FLOW` is `steam_keys`: Connect, Reconnect and Change key on the Steam row open the key dialog straight away, with the warning as its note and its intro saying Moth reads the library with a key. First run: `steam_fallback.window` is false, so Connect on the Steam tile opens the same key dialog (`SteamDialog`, rendered by `Stores.tsx`); the tile says it reads "Your library and play time, read with a Steam Web API key" and carries the warning until Steam is connected. The profile-name form is gone from first run, and the QR component offers only the Steam window (when on) and the key. A phone already used the key flow in Settings (`paste_code_only`); its first run opened the Steam window and now opens the key dialog too. The dev fixture refuses `steamLoginStart`, `steamQrStart` and `steamConnectProfile` as the app does, and a key saved in the dialog shows Steam found.
- **Copy.** Two new keys: "Needs a Web API key" (the row) and "Your library and play time, read with a Steam Web API key" (the tile). Everything else is reused (the warning, the key dialog's words, "Use a key instead"). No key became unused, so none is removed.
- **Turning it back on** is a new decision: it brings back Steam's sign-in page, with its QR option, inside Moth. With it on, the window, the profile name, keyless connections and their public-profile reads work as described below.
- **Its words.** `verify`'s three refusals ("Could not reach Steam to confirm the sign-in." and the two "... confirm the sign-in.") are catalogue keys, and `confirm` gives them to the page in the reader's language through `refusal`, with `ANSWER_UNREADABLE` going through `classify_named`. The "Steam signed you in but ..." sentences of `link` and `steam_setup::connect_session` are catalogue keys too: `sign_in_failed` logs the raw error and hands back the fixed English sentence, which goes through `classify` and is then translated where it is shown (`confirm`, `steam_qr::save`). The key dialog's "Steam accepted the key but ..." pair leaves `connect` as `IpcError::with_detail` in the reader's language, the raw error kept as the detail (test: `a_key_steam_accepted_that_cannot_be_saved_*`).

- `steam_login_start` opens the sign-in window, `steam_login_cancel` closes it, `steam_connect_profile(name)` is the fallback by profile name. All run on the writer (`writer::run`) except the window itself. The result reaches the page as the usual `store-connected` event.
- A session is claimed once; its nonce never reaches the log. Steam is asked to confirm the exact assertion (`check_authentication`); only its yes gives the account. A window that cannot open makes `steam_login_start` reject, and the page shows the "can't open" state with Pair a device.
- `steam_profile` is a marker file in the data folder, so there are no new locks and no lock-table row. Without a key, `library_update` and `sync` read the public profile and games documents (`hoursOnRecord` for hours); a private list is reported as such and the page retries when the window regains focus.
- Disconnect deletes nothing: the tile returns to idle and a toast says so, with no Undo.

## Steam sign-in by QR (Nenad 2026-11-20, `steam_qr.rs`, `moth_core::steam_qr`)

### Switched off (Nenad 2026-11-25): `STEAM_QR_SHIPPED = false`

Right after connecting with the QR sign-in, the owner's real Steam account was locked as "hacked". The likely reason is what the sign-in looks like from Steam's side: Moth's `BeginAuthSessionViaQR` names a MobileApp device ("Moth", `platform_type` 3, no `os_type`) but runs on a desktop with a `Moth/...` user agent; it keeps the refresh token, mints access tokens with `GenerateAccessTokenForApp`, and the first sync then makes over a thousand authenticated Web API calls. That is the pattern of QR-phishing token theft (a lure gets a QR approval, the thief keeps the session and pulls the account's data), so Steam's security can read it as a stolen session. The owner approved switching it off. The code and its tests stay, behind one constant.

- **The switch.** `moth_core::steam_qr::STEAM_QR_SHIPPED`, a `const bool`, not a cargo feature, so every QR test still compiles and runs against the local stub. It is `false`.
- **What it closes.** `steam_qr_start` refuses with "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session." and makes no call (`start_if_shipped`); `steam_qr_poll` has nothing in flight and answers "expired" without a call (`poll_if_shipped`); `steam_setup::connect_session` refuses, so no token can be saved; `signed_in` is false, so Settings never shows Steam as signed in with the app; `steam_qr::call`, the only function that builds an `IAuthenticationService` request, returns nothing outside tests, so no build with the switch off can reach Steam's sign-in endpoints whatever the path (start, poll, mint, renew or revoke).
- **A token left from before.** A sync's `access_for_sync` deletes the saved `steam_session` from the secret store and drops the cached access token, with no call to Steam: no `GenerateAccessTokenForApp`, and no `RevokeToken` either, because a revoke needs an access token minted from the very token first. The sync then uses the Web API key or the public profile as if no sign-in were saved; a Steam that was connected only by QR reads as not connected and is connected again with a key. Disconnect (`forget`) deletes the token the same way, without a revoke; Delete all removes it with the other keychain entries as before. The failures the sign-in left in `store_sync` ("couldn't refresh the Steam sign-in", "Steam did not answer when Moth asked for a fresh sign-in token") read as nothing (`steam_qr::leftover_failure` in `sync_state::load`), so no "Steam sign-in expired" or Reconnect remains for a sign-in that is gone, and deleting it marks the Help list's "Store sign-in expired" problem for Steam fixed.
- **Pages.** The Steam row's flow was `steam_window` (`settings_view::STEAM_FLOW`) instead of `steam_qr`: Connect and Reconnect opened the Steam window (OpenID) with "Use a key instead" and the warning above under it (`StoreRow.steam_connect`, the one new string); the key dialog opened from the Steam row shows the warning too. A phone still gets the key flow. First run: `steam_fallback.qr` is false, so Connect opened the Steam window, and the Steam tile carries the warning (`steam_fallback.warning`) until Steam is connected. Since the Steam window was switched off as well (section above), both open the key dialog. The frontend follows the view, not a constant of its own. The dev fixture's `steamQrStart` refuses the same way. The `steam_qr_*.json` scenes in `app/src/api/fixtures/first_run/` stay for the QR component's tests, which feed the views as they would be with the switch on.
- **Turning it back on** needs a deliberate decision, not a one-line flip: the device details would have to stop claiming a phone, the first sync would have to be paced far below a thousand calls, and the lock this caused would need to be understood first. Tests assert the switch is off (a `const` assertion in `moth_core::steam_qr`) and would need revisiting with it. Until then everything below describes the code as it was built, not what ships.

Steam now connects like GOG and Epic: one sign-in, no key to fetch and paste, and a private profile reads. The person scans a QR code with the Steam app and approves there; Moth keeps the session's refresh token. This overrides v22's "OpenID returns only the Steam ID" (decision in `review/log.md`). No password is ever typed into Moth (CONNECTORS_NEXT_SPEC S5), so `BeginAuthSessionViaCredentials` is not used. The Steam window (OpenID), the profile name and the Web API key stay as the other ways.

- **Wire format.** Each call is `POST https://api.steampowered.com/IAuthenticationService/<Method>/v1/` with one url-encoded form field, `input_protobuf_encoded`, holding the base64 of a protobuf message; the answer is the raw protobuf message with Steam's EResult in the `X-eresult` header. The few fields are encoded and decoded by hand in `moth_core::steam_qr` (no protobuf crate): `BeginAuthSessionViaQR` sends only `device_details { device_friendly_name: "Moth", platform_type: 3 }`; `PollAuthSessionStatus` sends `client_id` and `request_id`; `GenerateAccessTokenForApp` sends `refresh_token`, `steamid` (fixed64) and `renewal_type`; `RevokeToken` sends `token` and `revoke_action: Permanent`. Field numbers and the transport come from the protobuf descriptors and web transport of the `steam-session` library (DoctorMcKay), which the Steam app's login follows; they were not checked against live Steam (the build machine cannot reach it).
- **Platform type.** MobileApp (3): over the Web API, Steam mints access tokens from a refresh token only for this platform type (`GenerateAccessTokenForApp` answers AccessDenied for WebBrowser tokens, per `steam-session`'s notes of 2025-04-30). The device name is "Moth", which the Steam app's Authorized devices list shows. Moth sends its own user agent and none of the mobile app's cookies.
- **The sign-in in flight** (`Flows`, memory only): `steam_qr_start` asks for a challenge and answers `SteamQrView` with the code drawn as one SVG path (`qrcode` crate, no default features, so no image crate and no dependencies; level M with a 4-module quiet zone). The page never sees the challenge address or any token. `steam_qr_poll` asks Steam once per call; the page calls it after `poll_ms` (Steam's interval, held to 1 to 15 s). A `new_challenge_url` redraws the code, `had_remote_interaction` hides it and says "Confirm on your phone.", EResult 9 or 27 (or five minutes without a yes) is "Code expired." with New code, EResult 5, 15 or 26 is a no, and four unusable answers in a row are "Can't reach Steam.". `steam_qr_cancel` drops it without a call; a yes that lands for a cancelled or replaced sign-in is revoked, not kept.
- **Saving.** On a yes the refresh token's `sub` claim gives the SteamID; `steam_setup::connect_session` (on the writer) links the account and saves the token, both or neither, and moves the GOG and Epic games and achievements the way `connect` does for a key. A failed save revokes the token.
- **Syncing with it.** `sync::open_run` asks `access_for_sync` (skipped while Steam is turned off or the sync is for another store): `GenerateAccessTokenForApp` gives an access token, kept in memory per data folder until five minutes before it runs out. Within 30 days of the refresh token's end Moth asks for a renewed one too; it replaces the saved token only while that is still the one renewed (under `disconnect::guard`). The access token goes wherever the Web API key went: `moth_core::steam_qr::credential_param` names the query parameter (`access_token` for a token, `key` for a key) in `GetOwnedGames` (with `include_appinfo` and `include_played_free_games`), `IWishlistService/GetWishlist`, the achievement and schema reads and `GetPlayerSummaries`. There is no second pipeline. A saved sign-in wins over a saved key.
- **Expiry.** A sign-in Steam no longer takes (HTTP 401/403, EResult 5, 8, 9, 15, 26 or 27, or a token past its `exp`) leaves the sync failure "couldn't refresh the Steam sign-in (it may have expired)", which `connector_state` reads as LoginExpired: "Steam sign-in expired." with Reconnect (which opens the QR code), and the inbox item. The token stays until a new sign-in or Disconnect, as GOG's and Epic's do. Steam not answering is a short failure of its own, never "expired"; with a key saved too, the key reads the library meanwhile without a failure.
- **Security.** The refresh token is a whole account session. It lives only in the secret store as `steam_session` (in `KEPT_IN_KEYCHAIN`, so Delete all removes it and the diagnostics leak test covers it), never in a JSON file, the database, a log, a sync payload, an error or the page, and it is used only for the calls above. Every call is https only (in a test build, the local stub at 127.0.0.1 and nothing else, so no test can reach Steam), with a 15 s timeout, a 64 KB cap and no redirects; nothing about a call but its status and EResult is logged. `logs/login.log` gets "qr: started", "qr: scanned" and the ending, nothing else.
- **Disconnect** (`steam_setup::disconnect` → `steam_qr::forget`) deletes the token and then, on a background thread, asks Steam to revoke it: an access token first (Steam wants one for the call), then `RevokeToken`. `RevokeRefreshToken` is not used: it takes the token's id and a signature over it that only the account's authenticator can make. A token Steam no longer takes is not revoked.
- **Pages.** Settings: the Steam row's flow is `steam_qr`; Connect and Reconnect open `SteamConnect` (the code, then "Use the Steam window instead" and "Use a key instead"); Change key opens the key dialog straight away; a row signed in with the app has neither the key field nor Change key. A phone cannot scan its own screen, so `paste_code_only` turns Steam back to the key flow there. First run: Connect shows the code in the Steam tile, with the Steam window and the profile name as the other ways. Every word is Rust's (`SteamQrCopy`); the code is dark on white in every theme for the phone's camera. Moth Designer will restyle it (`.sq-*` in `styles/settings.css`).
- **Hosts.** Only `api.steampowered.com`, which Moth already calls; the webview loads nothing new, so the CSP is unchanged.
- **Untested against live Steam:** the form encoding being accepted (the Steam app's library sends multipart; Moth sends url-encoded), the answers being protobuf rather than JSON, the EResults for an expired code and a no, Moth's name in Authorized devices, the access token being accepted by `GetOwnedGames`, `GetWishlist` and the achievement calls for a private profile, renewal, and `RevokeToken` with the refresh token. The stub-server tests cover Moth's side of each.
- **Known gaps:** none recorded. First run on a phone never offers the code, and the translated settings fixtures in `app/src/api/fixtures/i18n/` are regenerated with the current flow.

## First run: variants, sizes, share image and clean-up (Phase 13c steps 5 and 6)

- **Model additions** (the only Rust behaviour added): `Reveal.share` (`RevealShare`) carries `share_stats` for both shapes (the client never counts) and the words of the Save as image panel (title, Portrait and Landscape with their sizes, Show my name, Save, the "Nothing is posted" line, the saved and failed toasts). `FirstThreeView.swapped_line` is the honest line shown in place of the plan line once a Swap changes the picks: recomputing the dates would need a new command that rebuilds the library input per Swap, so the line says the dates change and that the plan dates them once the person starts. Unknown stores (not in the brand registry) draw the hand glyph in grey, as a store logged by hand.
- **Removed**: the old four-step onboarding (`get_onboarding_view`, `onboarding_done`, `OnboardingView`, `OnbStore*`, `ImportStep`, `settings_view::onboarding_stores`, the `onboarding-N` fixture scenes, `getOnboardingView` and `finishOnboarding` in the API). `moth-core::onboarding` keeps `GOAL_MIN`, `GOAL_MAX`, `goal`, `GoalStepper`, `WeekChoice`, `thousands` and `plural`, which first run and Tonight use.
- **Lighting at 5,012 games**: the Rust sample is 600 covers, and the page puts at most `FIELD_DOM_MAX` (260) of them in the DOM; at 92px covers about 80 are in view at 1440x900, about 125 at 1920x1080 and about 23 on a 412px phone, the order is a stable scatter so any prefix is a fair sample, and the most played game is always inside it.
- **Keyboard and controller actions** (`shell/keymap.ts`): `firstrun-primary` (Enter off a button; on First three that is Start, so A finishes setup in one press), `firstrun-back` (Esc, Backspace outside a field, PageUp; B), `firstrun-swap` (X, on the card holding focus, else the first card that can swap) and `firstrun-next` (PageDown). `FirstRun` registers a controller with the shell; screens that own an action hand it over with `useScreenActions`. The Phase 13d gamepad layer maps pad buttons to these names; it is not built here. Dialogs (including the share panel) take Esc first.
- **Sizes** are `styles/firstrun-c.css`: phone rows and one column with 44px targets, and `[data-tv="1"]` with a 96px safe margin and 24px body text written as `calc(24px / var(--ui-zoom))` because the shell scales a TV with `--ui-zoom`. The fixture opens any step with `?firstrun=<scene>&firstrunstep=N&steam=1`, and `&land=MS` on `store_failed` lets Epic land after MS milliseconds with a sync-progress event so the numbers can be watched updating in place.
- **Save as image** (`firstrun/share/`): `spec.ts` builds `FirstRunShareSpec` (`kind: "firstrun"`) from the view only; `card.ts` draws it with the Rewind card's frame, mosaic, mark and fonts (`rewind/share/canvas.ts`, `draw.ts`, `covers.ts`) and renders 1080 x 1350 or 1920 x 1080; `SharePanel.tsx` is the small dialog (preview drawn by the same code, Portrait or Landscape, Show my name on by default, which removes both name and handle). Saving goes through `useCardImage`, shared with Rewind's `useShareImage`, so Rust opens the Save dialog and the page never names a path. Covers are the person's own: the lit game, then the view's cover list.
- **Known gaps**: a cover with no cached picture draws the generated placeholder, whose text is the appid (the lighting list carries no names); the plan line after a Swap is not recomputed.


## Played days are local days (`SessionRow::try_domain`, `views::local_stamp`)

Stored session stamps carry whatever offset their writer had; the watcher writes UTC. A "played day" (last played, set aside taking effect, Tonight's days quiet, the planner's gap offers, `placement::played_days` and `is_live`, the comfort-replay tag) is the day in the person's own zone. Playing at 21:00 on 16 Oct in UTC-5 is stored as `2026-10-17T02:00Z` but belongs to the 16th; reading it as the 17th made a set-aside that night (stored 16 Oct) never take effect and gave Tonight `days_quiet = -1`.

The conversion happens once, in the impure layer: `SessionRow::try_domain` returns a `domain::Session` whose stamps are rewritten to the offset the system zone had at that instant (`Session::in_zone`, the zone is an argument; `try_domain_in(tz)` takes it explicitly and `views::compute_games_in` takes `today` and `tz` so tests inject a fixed zone). Every pure function in `moth-core` then keeps using `start.date_naive()`, which is the local day, and none of them reads a clock or a zone. Do not build a `domain::Session` from a row any other way.

A placement time that cannot be turned into a stamp says so ("08:30 doesn't exist on Sun 29 Mar (the clocks change then)"), not "past midnight", which is kept for play that really would run past the end of the day.

Small guards: `json_io` keeps a fixed set of 64 path locks (a path picks one by hash) instead of a list that grows with every file written; the itch.io read counts a page as stalled when it adds neither a new game nor a new unreadable key; `times_up::write` removes its temporary file when the write or the rename fails; the smoke-test scratch copy refuses a non-UTF-8 path with an error instead of copying to a wrong name.

The other direction, a wall-clock time the person typed (Log a session, the Year editor) to a stamp, is `moth_core::dateutil::resolve_local`, fed by `views::local_stamp` (the system zone). It uses the offset in force on that day, not today's, so a July session logged in October keeps `+02:00`. At a clock change an ambiguous time takes the earlier instant, and a time that doesn't exist moves to the first moment that does (02:30 on the spring change becomes 03:00). The resolver is a parameter, so tests pass a hand-made zone with DST rules instead of the machine's.

### Review fixes: undo comparison, token files, import statuses

- **Undo compares set-like prefs without order.** `undo::revert_changed_fields` puts a field back only when it still equals what the change left. `hidden`, `wishlist`, `wishlist_alerts`, `endless`, `dismissed_gaps`, `finished_before_moth`, `dismissed_wishlist_import` and the shelf lists inside `tags` compare as sets (the database hands them back in its own order, so a push at the end of the in-memory list never matched the reload). `selected` (Up next) and `shelves` are ordered and compare order-sensitively. `repo::string_set` now loads in insertion order (`ORDER BY rowid`).
- **Undoing a session edit never deletes another row.** Every session undo (`UndoEntry::SessionsById`, `Import { session_ids }`, `LiveStop { saved_row }`) removes rows by id, never by start, so another game that started at the same moment survives. `restore_sessions_by_id` uses a plain `INSERT`; the restored row keeps its start, since sessions are keyed by row id and two sessions may share a start.
- **Store token files are owner-only from creation.** `fetch::save_auth` (gog_auth.json, epic_auth.json: refresh and login paths) goes through `secret_file::save_atomically`, which drops a stale temp file and creates the new one with mode 0600, so there is no moment a refresh token is world-readable.
- **Import statuses match whole words, negations first.** `data_io::parse_status` reads the cell as lower-case words (apostrophes removed). "Unfinished", "Incomplete", "Not completed", "Never finished", "Didn't finish" are not finishes (no status); "DNF" is Dropped; a negated finish next to a drop word ("Dropped, unfinished") is Dropped. Finish words: complete(d), finish(ed), beat, beaten, mastered, as whole words only ("Completionist" is still no status).
- **Remote Play end event carries the question id.** `remote-play-ended` is `number | null`: the id of the question the stream left (`Ended::Asked`), null when it was saved to a game. The inbox hook opens only that question.
- **First run swallows the global shortcuts.** `keymap.ts` has a `firstrun-swallow-globals` binding (Ctrl/Cmd+K, `/`, Ctrl+1/2/3/`,`, Ctrl+L, `?`) active while first run is open, including over dialogs opened from it.

### Review fixes: launching (Phases 14-15)

- **A rescan keeps each emulated game's own choices.** `emulators::scan` upserts: it updates what the scan owns (system, folder, file, name, region, discs) and deletes only rows whose file is gone from a folder that was read. `emu_games.emulator` (the "How it starts" choice) is never written by a scan. A renamed file is another game (its appid comes from the cleaned name), so its old row goes and the new one starts with the system's default. Removing a folder still drops that folder's rows, and their choices with them.
- **Crash recovery for emulated games.** After a restart the in-memory list of games Moth started is empty, but `with_emulator_files` matches an emulator process whose command line names a game file, in both `recover_after_crash` (first running list) and every poll, so the recovered session is kept (test in `watch.rs`). A Windows game started through umu is not matched this way (its program is not registered), so a restart while one runs ends its session at the last heartbeat; it is recorded up to then and the next poll sees nothing to follow.
- **Games Moth started count for focus and the busiest-game tie-break.** `launcher::pid_owners` gives the started program's pid (while it runs) and, on Linux, every process carrying the start's marker or the game's `WINEPREFIX`. The poll adds them to `pid_appid` (only when more than one game runs, the only time focus or CPU decide anything; a detected match of the same pid wins) so `focused_appid` and `game_cpu_scores` credit them, children included through the ancestor walk. Without a window to say otherwise (`real_focus` none), a running launched session is also never replaced by CPU alone (`launched_session_runs`); a focused window of another game still switches after `FOCUS_SWITCH_POLLS`.
- **Cover lookups fail closed everywhere.** The emulator cover fetch goes through `emulators::fetch_covers_if_allowed`, which asks `covers::lookup_allowed`: an unreadable switch means no request. `routines::auto_sync_on` (it gates the scheduled store syncs) now reads an unreadable switch as off too. The toggles map always carries every default, so a missing key cannot occur on a readable database.
- **Delete all moves the Proton prefixes, it does not delete them.** After the safety backup and before the wipe, `delete_all::keep_prefixes` renames `<data>/prefixes` to `<data parent>/moth-prefixes-<stamp>` (never inside the data folder, never over an existing folder). If the rename fails (another filesystem) it copies the tree keeping symlinks as links (a prefix's `z:` points at `/`; nothing is followed) and removes the original only when the copy finished. If that fails too, the prefixes stay where they are, `wipe_keeping` skips them, and `done.message` says so. `DeleteResult.prefixes_kept` carries the new folder; the words come from `moth_core::data_copy::delete_done(backup_dir, &SavesKept)`.
- **Slow commands are off the main thread.** `play`, `play_with_proton`, `scan_emulated`, `remove_emu_folder`, `set_emu_default`, `set_emu_game_emulator`, `get_launchers`, `set_launcher_use` and `finish_first_run` are `#[tauri::command(async)]` (they run on the thread pool). The umu id lookup (`proton_run::game_id`) keeps a found id in `umu_ids`; a failed lookup is remembered in memory for ten minutes (`LookupMisses`, the clock is an argument of `game_id_with`) and answers umu's default meanwhile, so an offline start does not wait four seconds each time.
- **First run's Play is Play.** `finish_first_run` calls `commands::play_with_plan`, the entry point the Play command uses (launch plan: Proton, emulator, `steam://`, Heroic, Lutris); its optional `launch: false` only records (no screen sends it). A hand-picked program that needs the one-time confirmation answers it in `play.confirm`, as Play does.
- **umu's first-run runtime download is not play.** A Proton start no longer begins the live session at Play. The started game is `awaiting_game`: `launcher::running` leaves it out and the poll calls `launcher::newly_running`, which looks for the game's own program under the started process or carrying the game's prefix (`game_process_appeared`: a command line naming a `.exe` that is not umu-run, GameMode or something under `\windows\`). From that poll the session runs (`StartLaunched`, start time = that moment). Limit: a Windows game started through umu that is not an `.exe` is not recorded until a rule is added.

### Review fixes: PR #6 round 3 (launcher output, ownership, scans, slugs, undo)

- **Launcher output.** A started game writes straight to `logs/games/<appid>-last.log` (append mode, owner-only
  mode set on every start, emptied at each start). Moth holds no pipe to the game, so quitting or restarting
  Moth cannot raise SIGPIPE in it. A ticker thread (every 500 ms, alive while Moth follows the game, not while
  the started program lives) cuts a log past 1 MB down to its last 64 KB, never to nothing; a start failure is
  classified from the last 4 KB read from the file. A burst between ticks can briefly exceed the cap.
- **Marker adoption.** After the started program exits, a process still carrying `MOTH_LAUNCH=<token>` (or the
  game's `WINEPREFIX`) keeps the session alive, except helpers: URL openers, browsers (exact executable names, not
  prefixes) and `steamwebhelper`, which inherit the marker from a game that opened a link. The `steam` client
  binary is not a helper. `alive_among` is pure and tested on fixture process tables. `/windows/` in a command
  line only means Wine's own folder when it sits right under a drive (`c:/`, `drive_c/`).
- **Emulator scans.** `walk` is depth-first in name order with an explicit 100,000-file limit. A game missing from a
  folder is dropped only when the folder was read in full and is not "empty because the drive is gone": a folder
  that was a mount point at the last scan (`emu_folders.was_mount`, device id differs from its parent's) and now
  is not is an unplugged drive; a plain folder the person emptied is pruned. Missing, unreadable or cut-short
  folders keep their rows, and the toast says which ("not available right now", "more than Moth reads at once").
- **Slugs.** `moth_core::emulation::slug_capped`: unchanged for names whose ASCII slug was theirs; names with
  non-ASCII letters, `+ # @ $ % * = < > ~`, nothing ASCII at all, or past the cap get `-<8 hex of FNV-1a over the
  NFC lower-case name>`. Ids minted earlier are found again before a new one is minted: emulated games by file path
  and then by `legacy_slug` + same name; local games by `commands::local_appid_for` (`legacy_slug` reproduces the old
  un-normalised derivation exactly). Heroic's `local:` ids still use the legacy slug.
- **Installed rows.** A scan never changes a hand-added (`manual`) row's source or path (`ON CONFLICT ... WHERE
  source <> 'manual'`); `mark_manual` always wins. A Heroic/Lutris place that failed to read (bad JSON, query or row
  error) does not count as readable, so its installs stay; only a NULL name/slug row is skipped.
- **Undo.** The database is opened before the token is taken; a failed undo puts the (remaining) entry back under the
  same token. A `Many` is flattened, so a retry resumes after the steps that already succeeded.
- **Smaller.** Dates from the planner are stored zero-padded; a launch that succeeded never turns into an error
  because recording it failed (a note instead); Start fresh refuses while the game runs; umu's default id is believed
  for a week, not forever; arguments are quoted so `split_args` reads them back unchanged; a legacy-data copy cut
  short is resumed (`files/data_copy_in_progress`); anti-cheat is matched after the causes that explain it.

## Review fixes: moth-core part 1 (PR 12)

- **Sequel or add-on (`game_kind.rs`).** A library entry with no store verdict is an add-on of an owned game only
  when the words after that game's name hold an add-on word (`content`, `pack`, `dlc`, `expansion`, `season pass`,
  `soundtrack`, `bundle`, `upgrade`, ...); "Deluxe", "Digital" and "Edition" and numbers may sit among them but
  never make one alone. A bare number or roman numeral is a sequel: "Portal 2" next to "Portal" is a game.
- **Store verdict precedence.** A store's explicit `game` verdict (Steam `type: game`, Epic `games`, GOG, itch)
  beats title words: "DLC Quest" and "The Making of Karateka" stay games. Only tool-like name rules (Tool, Engine,
  Tech test) still override it, because Steam labels Wallpaper Engine and similar apps as games. Name rules and
  genres decide alone only for `Source::Default` entries. "Education" is no longer a software genre. An Epic
  `mainGameItem` without a title does not make an add-on, and `child_label` only cuts the parent's words when the
  name starts with them.
- **First-run case order (`first_run/cases.rs`).** Data first: any game in the library means first run is never
  `NoStores`, and a store whose later sync failed still counts as connected while it holds games
  (`StoreIn::has_data`), so Lighting, Reveal and First three run and `StoreFailed` names the warning. `NoStores` is
  only an empty library with nothing importing. Nearly done means over 80% and under 100% everywhere
  (`picks::is_nearly_done`). "Tonight" in the First three plan line needs a pace that can finish it (left hours at
  most a quarter of the weekly hours, capped at two) and is said for one pick only.
- **Native Epic log (`installed/epic.rs`).** `installations.jsonl` is append-only and the last line per installation
  wins, so only its tail is read: `tail_lines(input, NATIVE_MAX_BYTES, NATIVE_MAX_LINES)` keeps the newest lines and
  drops a partial first line. The file reader must read the last `NATIVE_MAX_BYTES` of the file (seek to
  `len - NATIVE_MAX_BYTES`), not refuse a large file. Epic `.item` manifests of separately installed add-ons
  (`MainGameAppName` is another app, add-on categories) and Unreal Engine installs (`UE_` app names, `engines`) are
  not games.
- **Hours in import files (`data_io.rs`).** When a cell has both marks the last one is the decimal mark
  (`1.234,5` is 1234.5). A lone mark followed by exactly three digits (`1,500`) follows the file: a `;` file or a
  file whose other cells show a decimal comma reads it as 1.5, a file showing a decimal dot reads 1500, and a file
  that says nothing reads 1500 and reports an "ambiguous" line in the skipped list. Reported lines are the file's
  own line numbers (`csv_text::parse_numbered`). "Barely finished" is Finished. A backup session that ends before it
  starts is skipped; two sessions with one start and different games are a conflict, not a silent duplicate. A
  leading `'` that the export put in front of a formula-looking name is taken off again.
- **Export columns (`data_export.rs`).** Library CSV: `name,status,hours,hours_recorded,hours_before_moth,store,
  estimate_hours`. `hours` is the total as shown; `hours_before_moth` is total less recorded sessions less hand
  fixes and is the only column an import reads, so export then import changes no total. An older Library file (the
  five-column header with a single `hours`) is read as totals: a game with recorded sessions takes no hours from it
  and the skipped list says so. A Sessions CSV is refused by the importer (headers `date` and `start`) with a message
  pointing to the Full backup.
- **Local-time export.** Sessions CSV columns are `date,start,utc_offset,game,store,device,hours`; date and start are
  the person's own clock in the zone passed to `sessions_csv`, with the offset that applied at that moment.
- **Live-session maths (`game_card.rs`).** Everything on the card is built from `total = played + live`. The stored
  estimate was built from played hours alone, so while a session is open the estimate is worked out again from that
  total (`estimate_now`): stepping up to extras, 100% or "done" happens at the right moment and "Left for you" is
  never "Done" just because live time was subtracted twice. The sentence names the tier it used (main story, main
  plus extras, everything) and never states a total below the hours played. The open session belongs to the copy
  being played (`CardLive::copy`) in the bar, the store shares (computed over the sum of the shown hours) and the
  device split, so it is never labelled as hours from before Moth. A plan row that is not late never shows negative
  spare days; the top month bar is the top month even below 0.1h; achievement percent rounds down unless complete.
- **Suggested handle (`account.rs`).** Always a valid handle: accents folded to ASCII, cut at 24 without ending on a
  separator, padded with three stable digits when under 3, and `player` plus digits for names with no Latin letters.
- **DST gap (`dateutil.rs`).** A wall-clock time in a spring-forward gap resolves to the first moment that exists:
  the gap is walked a minute at a time, so 02:10, 02:30 and 02:59 all become 03:00, and a half-hour gap ends on the
  half hour. An ambiguous time still takes the earlier instant.
- **Smaller.** `art_image` has a `TooManyPixels` refusal (a side over 8000 px) with its own sentence instead of "too
  small"; `fill_hours::valid_hours` validates after rounding; copies with no usable name are never merged; art
  sources try the next key when the first is not allowed; XML entities decode `&amp;` last and manifest tags may be
  split over lines; `fh(0.995)` is `1h`; installed matching: bracket-only names keep a key, `Name.v1.2` loses its
  version, a store's install only matches that store's games, case is kept on Linux paths, UNC admin shares and
  `\\?\C:\` are system folders, folder names empty after cleaning are dropped, `C:\Game.exe` has folder `C:\`.
- **Left as it was.** First-run lit covers and the "played before Moth" total use store hours on purpose (the copy
  says "before Moth"), while picks use `max(played, store)`. The Fix-hours stepper floor stays `played_hours - step >=
  0` (a live session cannot be stepped away), and the card's group label for mixed-kind copies is unchanged.

## Review fixes: watcher, launching and scans (PR #6 follow-up)

- **Heartbeat semantics.** `watch_status.json` has `updated_at` (when the file was written, which the live status
  reads to say whether a watcher is alive) and, on a failure note, `last_ok_heartbeat`: the last time a running
  watcher actually looked. `write_watch_failure` copies it forward from the previous file and never refreshes it, so
  a multi-minute `Watcher::start` failure is not credited as play; a failure note with nothing to carry forward means
  no heartbeat. `bridge::WatchStatus::observed_at` is what crash recovery uses (`watch::previous_heartbeat`), parsed
  with `try_parse_dt`: a malformed or empty value is no heartbeat (recovery then ends nothing, the conservative side)
  and never a panic. `views::live_status` still reads `updated_at` (another owner's file).
- **Pid map covers folder matches.** `pid_appid_map(exe_paths, game_dirs, cmdlines)` maps a process to its game by
  registered program name first and then by game folder (`directory_owners`, the same longest-folder-wins rule as
  `match_by_directory`), so Wine/Heroic/Epic games found by folder get focus credit and a CPU score in the busiest-game
  tie-break.
- **Pending sessions.** `live::SAVE_LOCK` serialises `save_pending` (watcher thread) and `persist_ended` (Stop): the
  one that saves a row first leaves the cloud device it carried in a small in-memory list the other reports, so the
  "Played X on Xbox Cloud" note is not lost. Each pending row is saved on its own; a taken start moves earlier by
  whole seconds (`free_times`, as `repo::append_session` does) instead of failing on `UNIQUE sessions(start)`. A row
  that keeps failing for a reason other than a busy/locked database is set aside after five polls into
  `ended_failed` (counts-only warning) so it never blocks the others or the poll.
- **One start per game.** `launcher::start` claims the appid (`StartClaim`, plus the `STARTED` list) before opening
  the log; a second Play for a game that is started, awaiting its program or mid-start spawns nothing, leaves the
  first log alone and answers "<name> is already running." (`play_game` checks `launcher::is_started` first and
  returns it as `problem`). A store-URL Play is recorded by the watcher; when another game's session is live or detection is paused it starts a timer instead (`url_play_needs_timer`), and otherwise lifts the exit block (`Action::Unblock`).
- **Coming back.** The latest session is picked by parsed instant, skips placed store hours (`untracked`) and hand-made
  ones, and skips rows whose start does not parse.
- **Remote Play transactions.** `step_one` runs the open-row change and the saved session / pending question in one
  `BEGIN IMMEDIATE` transaction (a failed save keeps the stream open to be ended again); `answer` reads the pending row,
  saves the session and deletes the row in one, so a second answer of the same question finds nothing.
- **Emulator revisions.** Files of one title in one region that differ only in tags ("(USA)", "(USA) (Rev 1)",
  "(v1.1)") are one game: `games_in` keeps the highest revision (`Rev N`, `Rev A`, `vX.Y`), then the first file by
  name, and lists the rest in `EmuGame::others` (not stored). Different regions stay different games. The scan's
  `games` counts games, not files.
- **Program candidates.** `launch_setup` tells helpers by whole words of the file name (split at separators, case
  changes and digits: `setup`, `updater`, `helper`, `unins000`, ...) plus a few long fused names (`crashhandler`,
  `dxsetup`, `dotnet`), so `Crashlands.exe` and `CrashBandicoot...exe` stay candidates.
- **Installs are removed per source.** `Scan` records `read` (a source with a location read in full) and `failed` (a
  location that is there but could not be read, or a manifest that could not be read); `Scan::removable()` lets only
  read, not-failed sources remove their own rows, and keeps rows under a Steam library folder that is listed but not
  there (an unplugged drive). A launcher that was never installed is simply not read, so its old rows stay until it
  is read once. `feed_watcher` removes the Epic folders/programs it wrote only when Epic may remove. A Steam
  manifest's `installdir` must be one plain folder name (no `..`, absolute or nested path).
- **Smaller.** The autostart `Exec=` argument is quoted and escaped per the Desktop Entry spec (`%` doubled; `"`
  `` ` `` `$` `\` escaped; control characters dropped); the saved-window check uses 64-bit maths; a dead Wayland idle
  connection reports no idle time; the Time's up budget file is written whole (temporary file and rename) under a
  lock shared by the command and the watcher; `find_program` ignores empty and relative `PATH` entries; the legacy
  data copy keeps symlinks as links; PlayStation device names (`PS4`, `PS5 Pro`) use the PlayStation logo; placement
  is checked, suggested and drafted in elapsed minutes between instants, so days with a clock change are 23 or 25
  hours long. A clean watcher stop (`live::end_for_watcher_exit`) ends only process-followed sessions: a by-hand or
  console timer keeps running across a quit and a restart, as `end_if_gone_after_restart` already assumed; only Stop,
  or a cloud timer's sleep gap, ends one.

## Data-integrity rules (review fixes, 2026-10-17)

- **Garbage in** (2026-11-24): `moth-core/src/import_garbage_tests.rs` lists every parser of data from outside (store and connector answers, launcher files, picked import files, chunks and adverts) and feeds each truncated, mistyped, empty, huge (50 MB, a million items), deeply nested, invalid UTF-8 and fixed-seed random input; a parser added later belongs in its lists. `src/import_garbage_tests.rs` runs the importers that write (every `ImportKind`, a Bottles folder, the launcher readers, the wishlist settle, PlayStation and Switch totals) on a database with rows and checks nothing it held is gone; a failed import changes nothing. Nothing panicked or lost data. Two answers read as data by design: RAWG takes non-JSON text with a name header as its CSV whatever the file is called, and a wishlist settle names unnamed wished games even when the store's answer was garbage.
- **Wishlist import** (`wishlist_import::settle`): the title lookups run first with nothing held. The write
  then takes `BEGIN IMMEDIATE`, loads the preferences fresh, applies only the wishlist delta (wishlist,
  origin, dismissed) and saves only when that delta changed something, so edits made during a sync survive
  and a failed fetch rewrites nothing. A wishlist id is never pushed twice.
- **Profile** (`repo::load_profile`): only "no rows" creates a profile; any other read error is returned,
  so a locked or failing database cannot spawn a second profile. The oldest row (`ORDER BY rowid`) wins.
  `linked_steam_id` propagates errors instead of reading as "Steam not connected".
- **`replace_appid_rows`** de-duplicates in order, so a duplicate in a list cannot roll back `save_prefs`.
- **Merging two games** (`merge.rs`): where both games have a row with the same key, `COMBINE` decides:
  hours (imported, manual, fixes, store minutes, snapshots, PSN) are summed, `completed_at`/`dropped_at`
  keep the earliest date, `installed_games.last_seen` the latest. Every other table keeps the canonical row
  and the dropped alias rows are listed in `PairReport::notes` (`TableMove.dropped`, shown by
  `merge_games_tool`). The whole run is one transaction; the tool has no app undo.
- **Game identity links** stay one hop deep: the canonical is resolved to its root first, existing chains
  are flattened, `(X, X)` rows are removed and a loop is an error. Merging a game into one that is already
  recorded as its copy is refused.
- **`json_io`**: `write_json` writes a unique temp file beside the target, fsyncs it, renames, fsyncs the
  folder and keeps the file's permissions, under a per-path lock. (The JSON-lines reader and appender had
  no callers and were removed in pass nine.)
- **Cancel** is checked and set under the `running` lock, and `RunGuard` clears it under the same lock, so
  a late Cancel cannot mark the next sync.
- **GOG/Epic without Steam**: their games live in the `cloud` bucket (`repo::CLOUD_BUCKET`, shown by
  `shown_buckets` when no SteamID is linked) and are moved under the SteamID by the first sync after Steam is
  connected (`adopt_cloud_bucket`). A single GOG/Epic sync with no sign-in says "GOG isn't connected yet.";
  only a Steam-only sync needs the SteamID. Callers that read `owned_games` by SteamID directly (placement,
  export) still see only the Steam bucket.
- **Undo of prefs** reverts per element for set-like lists and per entry for maps (hide A, hide B, Undo A
  shows only A); ordered lists and scalars revert whole and only if untouched since. When nothing could be
  reverted the undo fails with `NothingToUndo` ("Nothing to undo - it changed again."); the token stays,
  A Settings Undo (`UndoEntry::Setting`) stores the value the change wrote (`after`) next to the old one and is refused with the same `NothingToUndo` when the setting no longer holds it (another device changed it since; audit A12). A game-link Undo (`UndoEntry::GameIdentity`) does the same per row: it carries the link and merge flag it wrote (`after`), puts back only the rows that still hold them, and is refused when none do. The profile, cover, launcher, launch-config, first-run and rewind entries touch device-local state and keep writing their earlier rows. A15: a merge's `fold` re-keys the journal's persisted Undo payloads (`auto_choices.undo`) that name the alias (`appid`, `parts`) to the main game, so undoing an old entry cannot write rows back under the alias; link payloads keep their own ids. The in-memory Undo tokens are not re-keyed (a token from before a merge that names the alias still writes under it; a known note). `merge_pair` re-keys the journal like `fold` does; a `parts` entry is re-keyed when it is the bare appid or `game:<appid>` (a `pair:` scope or a rule's value naming the alias is not). A game-link Undo does not count a row it rewrote unchanged as put back.
  and a `Many` skips such a step. Undoing `start_at_login` calls `desktop::reconcile`.
- **Panic hook** (`problems::record_panic_in`) uses `try_lock` on the write lock; when it is taken (a panic
  inside a section that holds it) the panic goes to `panic-pending.jsonl`, folded into `problems.json` at the
  next start.
- **Watcher heartbeat** (`views::watcher_alive`): an unreadable, stale or future-dated `updated_at` is "not alive".
- **Year edits**: merge ends at the plan's end (the last piece's start plus its minutes when it has no end),
  rejects a repeated id, and checks every row it touched; Move needs a known game. A saved change gets its undo
  token before the answer is built (`undo::push_then_build`); if the answer cannot be built the change is taken
  back, so a retry never applies it twice. Tonight's `change` does the same.
- **Hand-adding a wishlisted game** adopts it: it leaves the wishlist, keeps its row and gets the chosen
  location; undo puts it back on the wishlist (and does not delete the row). The chosen folder or program is
  only used up when the add worked. `add_by_name` into the Library does the same.
- **Connecting Steam** links the account first, then stores the key in the secret store; a failed store puts the old link back.
- **Move to front** queues a game that was not in Up next and clears what had taken it out, like Add.
- Every Library command that changes data checks the wipe flag first.


## Phase 16 notes (2026-10-18)

- **Epic image hosts** (`moth-core/src/art_hosts.rs`): Epic changes its CDN names, so `epicgames.com`,
  `unrealengine.com` and `epicgamescdn.com` are allowed as domains (the name itself or any subdomain, matched
  on a dot boundary: `evilepicgames.com` is refused). Still https only, default port, no credentials.
- **PlayStation colour**: `year_view/platforms.rs::device_color` uses `devices::is_playstation`, the same rule
  as the icon and logo, so PS3, PS4 and PS5 Pro share the PS5 colour.
- **Launcher tests** wait on conditions (`wait_for`, 20 s deadline) instead of fixed sleeps. Stand-in games
  that must outlive a check run until a `release` file appears, so a slow machine cannot end them early.
  The test for the log cap first waits for the log to pass half the cap, then for the game to end, and
  reports the peak.

## Phase 17 step 5: game card data (2026-10-18)

Backend half of the new game card; the React screens are rebuilt separately.

- **Ownership is per copy.** `prefs_ownership` is keyed by appid already, so a copy's ownership is a row
  under its own appid (Digital is the default and stores no row). `library_set_copy_ownership(appid,
  copy_appid, kind)` goes through `change()`, so it is undoable and wipe-checked. The old game-level
  `library_set_ownership` command was removed (A25); the game-level
  `CardGame.ownership` the subscription notes read is still the first copy's row.
- **Add another copy / Split** are `library_add_copy` / `library_split_copy` / `get_add_copy_candidates`:
  the code behind the removed `library_same_game` / `library_not_same_game` (`link_change` / `unlink_change`), so the
  identity rows and their undo are unchanged. The card view lists them in `details.sections.copies`
  (`can_add_copy`, `can_split`, `merged_line`).
- **Hide from library** is one command, `library_hide(appid, reason)`. `not_a_game` writes the person's
  kind choice (`kind_choice` = not_game, so the title leaves the statistics) and clears the hidden flag;
  `dont_want` writes `prefs_hidden` only (the grid hides it, the statistics keep counting it) and hands a
  not-game choice back. One reason at a time, so a game is never in both lists. `library_show_again`
  clears the hidden flag and, when the game is currently left out as a not-game, sets an explicit
  "this is a game". Both are plain prefs edits, hence one `UndoEntry::Prefs`. The old `library_set_hidden`,
  `library_set_kind` and `library_set_ownership` commands were removed (A25).
  `actions.hide_reason` on the card and `hide_reason` on the Library tile say which applies. The tile's
  filter keys are unchanged: dont_want games are under Hidden, not_a_game games under Not games.
- **Session type.** Recorded = the watcher, a store or Remote Play wrote it (`kind = auto`); Logged = by
  hand or placed from a store gap (`kind` manual or untracked); Timer = ended from Moth's own timer. The
  database had no record of the last one, so `session_timer (start)` is filled when a Timer session is
  saved (`live::insert_pending`) and read into `World::timer_starts`. Older timer sessions show as
  Recorded; the table is not part of a backup.
- **Where your hours come from** gets one flat `bar`: Before Moth first (total minus every recorded and
  logged session), each device's recorded hours (not hand-logged ones), then Logged by hand. Device parts
  carry the brand id from `devices::device_logo`. The older Stores / Devices rows are unchanged.
- **Achievements in the overview** (`overview.achievements`): earned/total, the rarest earned flagged, the
  full list for "See all" and the three newest unlocks. The old `achievements` tab is still built.
- **Achievement names and unlock dates (`steam_stats.rs`).** Each `list` item in `achievements.json` now
  also holds `name`, `description` and `unlocked_on` (a local `YYYY-MM-DD`), read back by `parse_list` into
  `StoredAchievement.name` / `unlocked_on` and through `from_stored` into the card. Dates come from
  `unlocktime` in the `GetPlayerAchievements` answer, already fetched, so they cost no call; a refresh
  that lacks a time keeps the date the item had. Names come from a third pass, `GetSchemaForGame`
  (`displayName`, `description`, English), once per game and re-asked after `NAMES_TTL_DAYS` (90) via
  `names_fetched_at`; it reports as the Achievements phase. The same protection rules as rarity apply: an
  empty or failed schema leaves `names_fetched_at` old (asked again next sync) and changes nothing, a
  partial one changes only the achievements it names, and a player refresh carries names forward.
  Old entries without these fields read as unnamed and fill in on the next refresh. The names pass starts
  with its own failure run so earlier rarity failures don't end it.
- **GOG and Epic** keep counts only (the GOG answer has per-item names and dates, but nothing stores them
  and the shape is unverified), so their cards still show no latest list.
- **About the game** names the store whose data filled the rows (`CardDetails.source`), so an Epic game
  never says "Details from Steam". Install size has no source yet (`size_label` is `None`).

## Phase 17: Year Overview in moth-core (2026-10-18)

- `year_view/glance.rs` builds `OverviewView::glance` (Where you play, Top game, Finishing, Your night) and `balance` (Shelf balance) from the period's `WindowFacts`, so they follow the This month / This year / All time switch. Devices count dated sessions only (hours from before Moth have no device); Top game and Finishing include them in the all-time window. Finishing is finished / (games played or finished in the period), so it never passes 100%. Shelf balance is games started in the period (`started_in`, which skips games with hours from before Moth) against finishes. Cards with nothing to say are left out; a period with no play has none.
- `weekday_averages` now stops at the window's last day, so a past month averages its own weekdays.
- Removed: `MilestoneRow`, `OverviewView::milestones` and `CardView::kind`. `OverviewView::kind` stays because Rewind's share card and the public page still name the player type.

## Start at login on every system (2026-10-18)

The login entry runs Moth by full path, never the bare name: a desktop session started by a display
manager (KDE on Wayland on NixOS, for one) does not always have the Nix profile on PATH, so `Exec=moth`
could fail without a trace. Order: the AppImage file when `$APPIMAGE` is set and this executable runs under `$APPDIR` or `/tmp/.mount_*` (`update::running_appimage`) (its mount point changes
every run), the profile link when `moth` is on PATH and is not a store path (survives updates and
garbage collection), else this executable. Linux and BSD write the XDG autostart file, macOS a
LaunchAgent (`~/Library/LaunchAgents/app.getmoth.moth.plist`, `RunAtLoad`), Windows the per-user Run
key. The macOS writer is built only on macOS and has no CI job yet; its plist text is unit-tested.
Tiling compositors with no XDG autostart support (sway, Hyprland, niri without `xdg-autostart`) need
the compositor's own exec line; Moth cannot do that for them.

At start the entry is brought in line with the switch as a writer job (`lib.rs` `reconcile_login_entry`), not on the main
thread after the window is shown: on Windows that is a `reg` process, and the window's event loop does not run until
`setup` returns. On the writer it also runs in order with a change of the switch made right after start.

## Phase 18 steps 1-2: year Rewinds and saved Rewinds (2026-10-18)

- `RewindScope::Year { year }` plays one finished calendar year (allowed when `year < today.year()`). `scope::year_input` reads
  the history as of 31 December of that year: the scoped input's `today` is clamped there (like a month's), later play is
  dropped, earlier years stay so year-on-year, all-time and "first year" copy keep working. The old year-to-date Rewind is gone,
  so list-style callers (`annotate`, `months`, `years`, `nudges`) no longer have a natural scope; `RewindInput.scope` is only
  read by `build`, and `rewind.rs` passes last year as a placeholder for them.
- `entry()` plays the newest playable finished month and, while none is, locks with "Your {this month} Rewind arrives on 1 {next month}".
  The January nudge for a year has its own dismissal key (`rewind:2026`; month nudges keep `rewind:2026-08`) and `month: 0`.
- `rewind_saved (uuid, scope_key, saved_at, json)`, scope key `month:2026-09` / `year:2026`. `rewind::build_view` serves the saved
  JSON when there is one; otherwise it builds and, when the Rewind is playable, saves it (unplayable ones are not saved so they can
  fill in later). A copy that no longer deserialises counts as missing and is rebuilt. Cover art is addressed by appid, so the
  copy holds no image bytes. Chapter 16 (Up next) is as of the day it was saved.
- `list_saved_rewinds` lists the playable finished months and years (newest first; a year sorts after its December) and saves any
  not yet saved, so the list never depends on which Rewinds were opened. Hours and games come from the live data, the Rewind
  itself from the saved copy; "Rebuild" brings them back in step.
- `rebuild_rewind(scope)` builds from current data and replaces the copy (refused when it would no longer play). It pushes
  `UndoEntry::SavedRewind` holding the replaced row (or none), so undo puts the old copy back.
- Delete-all removes `moth.sqlite3`, which holds the table; the Full backup carries the copies as `saved_rewinds`
  (a record: a restore does not replay them, they rebuild from the sessions).

## Children run in the outer environment

The nix wrapper replaces `LD_LIBRARY_PATH` and the GIO/GTK/pixbuf/GStreamer search paths for the webview, and
before doing so exports each original value as `MOTH_OUTER_<NAME>` (`outerVars` in `flake.nix`). Everything Moth
spawns for the person (`xdg-open`, launcher URLs, games, emulators) goes through `outer_env` so it gets those
originals back; otherwise Lutris/Heroic handlers crash on Moth's library paths. The variable list exists in both
`flake.nix` and `outer_env.rs::VARS` and must be kept in step. In test builds `outer_env::open_url` opens nothing:
it adds the URL to the calling thread's `outer_env::OPENED`, so a test can check what Play would have opened.

Play starts the clicked copy when it is installed or has a launcher (`commands::launch_copy`); otherwise another copy of
the same game with a launcher, else another installed copy. So an Epic entry beside a Lutris install starts Lutris rather
than sending Heroic to install it, and a merged Plan row listed under a copy that is not installed still starts the game.
A copy with an installed row or a launcher is answered from that table alone; the library is only loaded to find
another copy.

## Newer Steam games' art

Steam moved newer games' art to hashed addresses (`shared.akamai.steamstatic.com/store_item_assets/...`), so
`library_600x900.jpg` and `header.jpg` on the plain CDN 404 for them. `art_fetch::steam_art` tries the plain paths
first and then asks `IStoreBrowseService/GetItems` (`art_sources::steam_hashed_candidates`) for the library capsule,
then the header. A `.miss` marker from before this is retried only after 30 days.

Tonight's "Open wishlist" opens the Library on the Wishlist status filter (`shell.go("library", { tab: "wish" })`).

## Installs whose folder was deleted by hand (Phase 16)

A scan keeps an install whose folder *and* its parent are gone, since an unplugged drive comes back. That kept a
hand-deleted game forever. Now `installed_store::ABSENT_KEEP_DAYS` (30) bounds it: once `last_seen` is that old
the next scan removes the row (an unparseable timestamp keeps it). The card's More menu also shows
"Remove from installed" (`handoffs::remove_from_installed`, built on `forget_game`) when Moth lists the game as
installed but its folder is gone; play history stays.

Undo (Nenad, 2026-11-25): the removal also deletes the game's `exe_paths` and `game_dirs` rows, a program or folder
the person picked by hand included, so it answers `InstallRemoved { toast, undo }` and the card shows the usual
Undo toast (`useUndoable`). `installed_store::remove_game` reads the three rows (every column of `installed_games`,
`detected_at` and `last_seen` included) and deletes them in one transaction; the undo entry
(`UndoEntry::RemovedInstall`) puts each back with `restore_removed`, exactly as it was, unless that slot was filled
again since (a scan found the game, or a program or folder was chosen), where the newer row stays. When every slot
was filled again, Undo says "Nothing to undo — it changed again." like the other undos. The rows are local tables
(no sync events), so nothing else changes.

## Play outcome wording (Phase 16)

`PlayResult.message` carries the toast ("Starting X…", "Launching X…", "Recording X.") from
`moth_core::play_text::message`, so the frontend shows what Rust says. The inbox labels stay in
TypeScript: their input (the count of items screens register) exists only in the
frontend, and the `MothApi` seam is async, so a render can't ask Rust for them.

## Release profile (pass nine, size)

`[profile.release]` is `lto = "fat"` and `codegen-units = 1` (was thin LTO, 16 units): the Linux binary went from 90.9 to
69.7 MB (`.text` 34.5 → 29.4 MB), the same profile serves the Android release library. It costs build time: about 18 instead of
14 minutes for the `moth` crates at `-j2` on a 4-core host (dependencies unchanged), more on CI where 16 units ran in parallel.
Left as they are, on purpose: no `strip = "symbols"` (another 6.7 MB, but the panic hook in `problems.rs` keeps the backtrace
frames whose symbol names contain `moth`, and a stripped binary has none), no `panic = "abort"` (the watcher's supervisor
catches a panicked poll), no `opt-level = "s"` (smaller, possibly slower; not measured).

## Android build (Phase 19 step 1)

**16 KB pages.** NDK 27 links with 4 KB segment alignment, and Android 16 phones with 16 KB pages show "This app isn't 16 KB compatible" on every launch of `libmoth_lib.so` (Google Play requires it too). `.cargo/config.toml` passes `-Wl,-z,max-page-size=16384` for the `aarch64` and `x86_64` Android targets. Check a build with `readelf -lW libmoth_lib.so | grep LOAD`: every `Align` must be `0x4000`.

`nix develop .#android` is the only place the phone is built: a fenix Rust toolchain with the four Android
`rust-std` targets, JDK 17, Gradle and an `androidenv` SDK/NDK 27.2 (platforms 35 and 36). The default dev shell
and the installed package never see it. `cargo tauri android init` made `src-tauri/gen/android` (committed;
`gen/schemas` stays ignored). Check with
`CARGO_TARGET_DIR=src-tauri/target-android cargo check --manifest-path src-tauri/Cargo.toml --lib --target aarch64-linux-android`
inside that shell; a separate target dir keeps it from invalidating the desktop build. The NDK is needed even for
`check` because rusqlite and ring compile C.

What a phone does not have is hidden in `platform.rs`: desktop forwards to `tray`, the native folder dialog and
window parent/centre/new-window options; mobile answers "no tray", "no folder picked" and leaves the builder as is.
`tray` itself is `cfg(desktop)`. Everything else (`launcher`, `proton_run`, `idle`, `single_instance`, the
watcher) compiles for Android unchanged, because none of it names a desktop-only API; the watcher's phone source is
Phase 19 step 3. Debug builds on a phone use the installed data dir (`app_data_dir`), never the repo-relative
`.dev-app`. `capabilities/default.json` is desktop-only, `mobile.json` is the phone window.

**Capabilities are least-privilege (review loop, ipc round 1).** The page reaches Rust only through
`invoke` (the app's own commands) and `listen` (`app/src/api/tauri.ts`). With no `AppManifest` in
`build.rs`, app commands need no permission, so each capability grants just
`core:event:allow-listen` and `core:event:allow-unlisten` (what `listen` and its unlisten call).
`core:default` (window, webview, path, app, tray, ... commands the page never calls),
`dialog:default` and `notification:default` are gone: the save dialog, clipboard, notifications and
the Android bridge are all called from Rust (`app.dialog()`, `app.notification()`), and those calls
are not checked against capabilities, only webview IPC is. `macOS` and `iOS` are dropped from the
platform lists (both are dropped targets). If a future feature calls a plugin or core command from
JS, add exactly that `allow-` permission here; an unlisted call is refused at run time.
Pages from remote origins (the store sign-in windows) are refused every command, because Tauri checks the
ACL for non-local origins.
Tauri counts every registered custom protocol (`art://`, `http://art.localhost`) as a local origin, so a page served from it would be allowed every app command: `art://` and the avatar route must only ever serve jpg/png/webp with an image Content-Type and `nosniff` (`ART_EXTENSIONS`), never HTML or SVG.
Round 2: `set_steam_credentials` and the Drive sign-in re-check the wipe flag after their network step and
before saving a secret, as `key_connector::connect` does.
The store sign-in windows are desktop windows; on a phone they open without a parent and are replaced in step 3.

## Android background usage (P16-lite A40)

- **Why.** The Rust core lives only with the Activity, so play while Moth is closed was only caught by the next
  open reading Android's own history, which keeps just a few days. A WorkManager job now reads for it.
- **Kotlin.** `UsageOutbox.kt` keeps the watched packages and a read cursor in `SharedPreferences` and an
  append-only `usage_outbox.jsonl` in the app's files folder; only that object writes it. `UsageWorker` (every 15
  minutes, best effort) reads resume and pause events for the watched packages since the cursor and appends them.
  Non-game usage never reaches the file. Plugin commands: `watchPackages` (stores the list and schedules the
  unique periodic work, or cancels it for an empty list), `outboxEvents`, `trimOutbox`.
- **Rust.** `phone_games::schedule_background` sends the mapped packages whenever a game is mapped or unmapped and
  at every sync. `AndroidUsage::events` joins a fresh read with the outbox (`moth_core::phone_usage::merge_events`:
  ordered, doubles dropped) and the import tells the provider where it got to (`UsageProvider::acknowledge`) after
  the cursor moved, which trims the outbox. `moth_core` stays the only place sessions are made; Kotlin writes no
  database. An import round also runs when the app resumes (`on_run_event` calls `phone_games::on_resume` and clears the secrets back-off on `RunEvent::Resumed`, and on Android on `WindowEvent::Resumed`, because the runtime emits `RunEvent::Resumed` only for a poll wake-up and keeps the loop in `Wait`).
- **Review round (android).** Only `ACTIVITY_PAUSED` is stored as an end; `ACTIVITY_STOPPED` is not read. Events are keyed by package only, and when a game switches activity Android orders them A.onPause, B.onResume, A.onStop, so A's late stop would close the session B just opened (splash screens and in-package ad activities would lose play). A pause always precedes a stop, so the stop adds nothing.
  `hasAccess` uses `checkOpNoThrow` below API 29, and counts `MODE_DEFAULT` as allowed when the app holds the
  `PACKAGE_USAGE_STATS` permission. Heavy commands (`usageEvents`, `outboxEvents`, `trimOutbox`, `forgetUsage`,
  `installedApps`, `watchPackages`, `shareImage`, `deviceState`, `installApk`) run on one background executor in `MothPlugin` and answer from
  there; `shareImage` and `installApk` hop to the UI thread only for `startActivity`. The other commands (`hasUsageAccess`,
  `openUsageSettings`, `scanPairingCode`, `openCameraSettings`, `multicastLock`, `launchApp`, `shareFile`,
  `sealSecret`, `openSecret`, `openUrl`) run on the thread the plugin is called on, which is the UI thread. `openUrl` (`outer_env::open_url` on Android, through `android_bridge::open_url`) starts `ACTION_VIEW` for `http` and `https` links only. `installApk` skips the copy
  when the file is already in `cache/update` and removes other `.apk` files there first; `share::sweep_on_start` also clears
  `cache/update` after a day. `deviceState` reads the Keystore key without creating it (`none` when it does not exist yet).
  `MainActivity` has an empty `taskAffinity`. An unreadable outbox fails the whole read, so the import neither
  moves the cursor nor trims. A saved cursor ahead of the clock (the phone clock was set forward) is ignored and the read looks back seven days, so that play is not skipped; duplicates are already caught. Delete all calls `forgetUsage` (cancels the work, clears `moth_usage` prefs, deletes the outbox)
  and removes `cache/share` and `cache/update`; `share::sweep_on_start` drops shared images older than a day.
- **Picked files on a phone.** The cover, profile-picture and report pickers return `content://` answers that `into_path()` rejects. Pictures are read through `app.fs().open` with the same byte cap (`change_cover::read_picked_file`), and the report is written through `data_io::write_picked`, as exports are. A write that fails after the provider truncated the file leaves an empty file, but the error is reported and nothing else changes. File names in toasts come from `app.path().file_name` (the provider's DISPLAY_NAME) on Android, with the URI parser as fallback; a purely numeric parsed name (`msf:1234`) counts as no name and the message says "the file".
- **Also.** `answer_notification_permission` runs off the main thread. The desktop loops and the run marker are
  skipped on a phone (see "Focus backends").
- **Unchecked.** Nothing here has run on a phone or emulator: the Kotlin was not compiled (no Gradle here), the
  `androidx.work` version is not resolved, and how vendors' battery
  savers treat the job are to be seen on a device.

## Session events (`session_events.rs`)

Every write to `sessions` goes through `session_events::record` / `amend` / `remove`: each appends
an event to `event_log` and then refreshes that one row from the log, so the table is a projection
and never the source. `sessions.event_id` links a row to its recorded event (`device:seq`). The
old `events` table, the JSONL event log and the `devices` table are gone (see Schema version).

- **Device id.** `install.device_id`, generated once per database (`d` + a uuid).
- **Old rows.** `migrate` (run from `db::init` after the v20 migration) gives each row without an
  event one under the fixed `origin` device, with seq = the row id, so row ids stay what the page
  knows. It copies the database to `<db>.pre-events-<stamp>` first, then checks `verify` (the whole
  log projected against the table, field for field) inside the same transaction and rolls back on
  any difference.
- **Rows added by raw SQL** (tests, old code paths) are adopted the first time anything changes
  them.
- **Undo.** `restore_sessions_by_id` removes the rows the edit left (a `Reverted`) and records the
  earlier rows again as new events under their old row ids. Reverting an amendment directly is a
  later step.
- **Not yet on the log:** `session_timer`, `psn_minutes`,
  `switch_play`, and everything that is not a session. `session_checks` answers do travel, as set events
  (`set_events::write_check`); two sessions that share a start keep their own rows (the second one's slot is
  `<start>#<event_id>`). `precision` and `attribution` live on the
  events only; the table has no column for them yet.
- `MOTH_DB_COPY=<copy of a real db> cargo test --lib a_copy_of_a_real -- --ignored` runs the
  migration and verify against a real database copy.

## Console events (`console_events.rs`)

`apply_psn`, `apply_days` (inside their sync transactions) and `finish_psn_connect` record the
raw console facts described in `moth-core/src/events/README.md`: `record_psn`, `record_switch`
and `forget_psn` (a different account signing in starts the history over, one second before the
next poll). `session_events::store` files them under `console:{account}`.

`migrate` runs on every open, after the sessions migration. If an account has baselines in
`psn_minutes` / `switch_play` and no console events, it writes first snapshots from those rows
(including lower readings and unreadable `-1` rows) in one immediate transaction and checks that
the fold reproduces the table exactly; a mismatch aborts without changes. The baseline snapshots
have no `last_played`, `device` or offset, and PlayStation names come from `owned_games`, so the
next real poll re-snapshots each PlayStation title once.

The tables stay authoritative for planning (merge re-keys and sums `psn_minutes`). `reconcile`
(called at the end of `migrate`) turns readings that arrived from another device into sessions: it
adds each derivation no session covers yet (by `basis`, or for older rows by place in `sessions` /
`switch_play`), written through `repo::append_session_based`, and lengthens an unedited Switch
session whose day grew elsewhere. `apply_psn` / `apply_days` pass the basis when they write, so
the device's own sessions are never added twice. A device that only received PlayStation events has
no `psn_minutes` baseline; reconcile does not fill it.

## Session references and event metadata (`session_events.rs`)

`session_checks` and `session_timer` point at a session by its `event_id` as well as the `start`
they used to be keyed by, so editing a session's start keeps its "kept" answer and Timer badge.
`link_references` adds the column and fills it on every open; readers go through
`referenced_starts`, which follows the event id while the session exists and falls back to the
stored start for rows whose session is gone. `switch_play.start` still names the session a Switch
day wrote: a session the person edited counts as taken over whatever its start, so it gains nothing
from an id. `sessions.precision` and `sessions.attribution` hold the recording event's values
(`measured` / `derived` / `lump`, `exact` / `confirmed` / ...) and are filled for older rows on open.

## Set events (`set_events/`)

`game_identity` stays the write path. After each write (`library_identity::write` / `restore`,
`merge_all`) `sync_identities` diffs the table against the log's latest sets and emits a
`Set{identity:{appid}}` for each difference (a null for a cleared link). `migrate` gives links that
predate the log their first sets and checks the log reproduces the table. Sets use the event key as
their `target`, so `load_prefix("identity:")` reads them all.

The same module records the lists and settings (`Synced` tables): `repo::save_prefs` calls
`sync_lists` before it commits, `set_settings_toggle` / `set_settings_value` / `backup::remove_settings`
call `sync_settings`, and `migrate` runs both on open and checks the log reproduces every table. Adding
a table to sync is one `Synced` entry (query plus how many leading columns are the key).

Every table `save_prefs` rewrites is synced the same way (the scalar settings, one row each, endless, wishlist
and its alerts / origin / dismissals, hidden, dismissed gaps, completed, finished-before-Moth,
dropped, set aside, ownership, kind choice, hour fixes, manual times, worth-noting, ignored store
differences), plus the tables with their own writers: `inbox_dismissed`, `acquisition_decisions`,
`fill_hours_dismissed`, `session_checks` and `ignored_processes`, and the tables a merge re-keys.
Those writers call `sync_lists` after their write; the tables stay authoritative.

`local_games` and `imported_hours` are the exception: they write through the log first (`set_events::put`), see "Hand-added games and imported hours sync".

## Folder sync (`device_sync/`)

`sync_folder(conn, root, key)` is one pass over a shared folder (SYNC_SPEC; the chunk format is in
`moth-core/src/events/README.md`). Layout: `<root>/Moth/devices/<device_id>/chunk-<first>-<last>`.

Files: `mod.rs` (`Report`, `StepError`/`at`, shared helpers and the re-exports callers use), `key.rs` (the sync key),
`files.rs` (chunk files in the folder), `export.rs` (sending own events), `own_id.rs` (own-id check and repair),
`import.rs` (taking chunks in), `unreadable.rs` (chunks that keep failing to read), `pass.rs` (pass turn, locks,
`begin`/`finish`, last pass), `folder.rs` (the folder pass and its loop), `resend.rs` (asks to send again),
`settings.rs` (Settings commands), `tests.rs`.

- **Export position per key.** The position is stored as `install.sync_out:<key fingerprint>`
  (`sync_out_drive:<fingerprint>` for Drive), so entering another device's code starts a full export
  under the new key. Old chunks stay where they are: the folder layout `devices/<device>/<fingerprint>/`
  and "readers read only the current fingerprint" (register A06) is not built; readers instead skip
  chunks they cannot open. Positions saved by earlier versions (no fingerprint) are ignored, so every
  install exports once more after updating; importers skip what they hold. Drive no longer treats a
  same-named file as proof of an upload: it downloads it and checks that it opens with the current key.
- **Export.** This device's events past the position above are sealed into one chunk, written to a
  `.tmp-` name, fsynced and renamed. If the folder holds no chunk ending at the saved export position (a new folder, a deleted one), the export starts again from the first event; importers skip what they hold. Chunk ranges tile without gaps (`first` is the previous `last` + 1,
  even if some seqs were deleted locally), which is what lets a reader detect a missing chunk.
  Folder and Drive export the device's own events and its pre-log stream; other devices' events are not relayed
  there (LAN does relay them).
- **Import.** Per other device (name must be a valid device id and a real directory, not a link), chunk
  files in order. `chunk_files` does not list a link or a file over `MAX_CHUNK_BYTES`, so the import stops at the
  gap that leaves; `read_capped` refuses a swapped-in link or an oversize file at read time, which is an
  unreadable chunk (retried next pass, later chunks go on). A chunk is skipped if already held. A chunk that fails to open is counted as `rejected` and logged. It is recorded
  as a sync problem ("a chunk from another device could not be read") only if no later chunk of the pass takes
  its range (`unreadable::standing`; a range an old code left and a new code re-exported leaves no lasting
  problem, and a problem recorded earlier for it is marked fixed only when the range is refused again and then held in the same pass; a record for a same-name file that a later code overwrote stays until the problem list's time window drops it, and its text has no device id). A refused chunk does not move the
  device's position: only an imported chunk does, so a later chunk starts only if it begins inside the range
  already held (a re-export under a new key restarts at seq 1, so old-key chunks that start at or before the
  held position are passed over). A chunk that cannot be read at all (I/O error, such as a OneDrive sharing
  violation, a file not downloaded yet, a permission) is passed over when the next chunk covers its range (it then
  imports and the failure is forgotten); otherwise it stops that device's stream for the pass like a gap and is retried next
  pass. It is remembered per (device, first, last) in the install table (`chunk_unreadable:<device>:<first>:<last>` holds
  the first failure time in seconds); once the same chunk has failed for an hour (`moth_core::events::unreadable`) each
  pass counts it in `Report::rejected` and records a `SyncFileUnreadable` problem with the error text (detail
  `device <full id>: events <first> to <last>: <error>`), at most once a day
  per device (`chunk_unreadable_reported:<device>`). The hour must be unbroken: each failure also stores its time
  (`chunk_unreadable_last:...`) and a failure more than ten minutes after the previous one starts the hour again
  (`unreadable::run_started`), so a file that fails now and then for days is not reported. The wording says the file could not be read, not that the sync code
  differs. A refused chunk that overlaps a standing unreadable chunk is held back in `unreadable::standing` (and any earlier `UnreadableChunk` for its range is marked fixed) until the unreadable file can be read, so no misleading "different sync code" record appears alongside an unreadable-file record. A successful read forgets the failure and, when it was the device's last, forgets the device's report stamp.
  The problem list groups by title, so every device's failures are one record: it is marked fixed only when no
  `chunk_unreadable:` key is left for any device; otherwise all report stamps are dropped so a device that still
  fails records the problem again on its next pass. Failures of chunks already held (taken over another
  transport) and every failure of a forgotten device are dropped the same way at the start of the device's import. A range held
  in several copies (Drive) is read copy by copy and counts as unreadable only when no copy reads. These problems are
  not sent as automatic reports (like `ClockOutOfStep`). `import_chunks_at` takes the time as an argument.
  Drive download failures (a 5xx, a timeout) go through the same path and show the same wording; the copy says the
  file may not have finished downloading, which fits loosely. Left as is.
  Trade-off: a chunk that is permanently damaged blocks that device's later chunks until its writer replaces it (the
  problem stays recorded). The writer does that by itself, see "Own chunk repair" below; a fresh pairing alone does not
  clear it, since pairing again keeps the key and nothing is exported again. The alternative let
  the gap spread, because a held higher seq makes `have_up_to` claim the lost events as held, so over LAN
  nobody resends them. Out-of-order delivery (new-key chunks arriving before the old-key ones are cleared)
  and temporary read errors are the two triggers this protects against. Accepted events go
  through `session_events::import` in one transaction: stored with `INSERT OR IGNORE` and the affected
  session rows refreshed. After any import `console_events::reconcile` runs.
- **Clock.** The writer's hybrid clock now continues from the newest event of any device, so a write
  made after receiving a remote event orders after it.
- **Key.** `load_or_create_key` / `adopt_key` keep the grouped-hex code through `secrets` (keychain or
  Android Keystore; see "Secrets and the keychain").
- **Applying sets.** `sync_folder` first records local table changes as sets (`sync_identities`, `sync_lists`,
  `sync_settings`), then exports and imports; each imported chunk is followed by `set_events::apply_remote` in the same transaction (a row that cannot be written is logged and skipped): every row where a
  synced table differs from the log is written or removed to match the log (the `WRITES` table lists key,
  value and timestamp columns per table; shelves, shelf games and session checks have their own cases).
  Because local changes were recorded before the import, every difference left is another device's.
  Set keys no longer carry the profile id (`norm` reads older keys that do), since paired devices have
  different profile ids; rows are written under the local one. Granularity is the row, last write wins;
  each scalar setting (hours per week, goal, sort order, milestones seen, plan slots, tracking since, onboarding done, week start) is its own row, `pref:prefs_scalar:<column>` (a virtual table over the `prefs` columns; `set_events::SCALAR_COLUMNS`), so two devices editing different settings keep both. The old one-array row `pref:prefs:` is still read, never written: `fold_legacy_prefs` gives a column the old row's value when the log has none of its own or the old row is newer, so devices that have not updated, and old backups, still load. A value of the wrong type for its column, or a column this version does not know, is kept unapplied. A `session_checks` answer for a session this device
  does not have yet waits (`Outcome::Waiting`) and is applied by `retry_unapplied` at the start of a later
  pass once the session has arrived.
- **Seed rows.** A first read inserts the default `prefs` row. For each scalar setting, while the log holds no value under its own key or under the old `pref:prefs:` row and it still equals the default, `set_events::sync` records it with wall time 0
  (`session_events::emit_seed`), so a fresh device that pairs does not overwrite the established
  device's hours per week, goal, sort order or `onboarding_done`. Logs that already carry a newer
  default set (an install paired before this fix) are not repaired automatically.
- **Passes and delete-all.** `begin` takes a read lock (`PASSES`) that the pass holds; delete-all takes
  it for writing (`block_passes`) before stopping the watcher, so it waits for a running pass and keeps
  new ones out. `begin` also refuses with "sync is paused: the data needs repair" while the database is
  flagged (see "Degraded open").
- **App wiring.** Commands `get_sync_view`, `sync_pick_folder`, `sync_now`, `sync_show_code`,
  `sync_enter_code`; a background pass every 60 s when a folder is chosen (`install.sync_folder`), skipped
  while Moth is wiping its data.
- **Pre-log rows travel.** Rows adopted at migration are events of the stream `origin-<device>` (see "Pre-log
  history is a stream"); folder, Drive and LAN carry it like any device. Only a bare `origin` stream that an
  older version never published is not relayed.


## LAN sync (`src/lan_sync/`)

Files: `mod.rs` (the port and timing constants and the re-exports callers use), `wire.rs` (`Limits`, `Wire`: the sealed
frames), `hello.rs` (the hello, `offer`, `take`, `gather`, `leave_shared_id`), `serve.rs` (the accepting side, `serve_one`),
`dial.rs` (`connect`, the `ask_live` probe), `peers.rs` (the saved peer list and the listening switch in `install`),
`pass.rs` (`sync_peers`, refusals, long silences, `follow_moved`, `run_if_any`), `commands.rs` (`sync_lan_set`),
`listener.rs` (admission, the accept loop, `Listening`, the announcement, `apply_listening`) and `background.rs`
(the cover and key steps, `nudge`, `start`); tests in `tests.rs`.

**Live game on the other device (2026-11-07).** The hello carries an optional `live` line (`PeerLive`: appid, name, start; `moth_core::events::lan`) while this device is recording and not paused. The other side keeps it in memory only (`peer_live.rs`, never written to the log) and `LiveStatus.elsewhere` shows it on Tonight when it is a different game from the one this device records. A line counts for 150 s (`LIVE_FRESH_SECS`) after the last hello that repeated it, so a device that goes off or stops simply fades. Fields over `LIVE_APPID_MAX`, `LIVE_NAME_MAX` or `LIVE_START_MAX` are refused or cut, and the worst-case hello still fits the first-frame cap. Older builds ignore the field and send none. On Android the phone's ongoing line (`phone_timer.rs`, ticks every 60 s) also covers a game recorded on this phone, behind the device-only switch `notify_recording` (Settings > Notifications, on by default; until 2026-11-23 it also covered a paired device's game, which now has its own lines, see "Games on your other devices"); a phone timer keeps its own line whatever the switch says, and only a timer asks "Still playing?". Timeliness: `live::notify_changed` runs one quick pass over the saved peers (`lan_sync::nudge`) when the line changes, and a peer's change reaches the screens through `LIVE_CHANGED` (`peer_live::take_changed`), otherwise the 60 s pass applies.

**Paid themes are gated in the backend (2026-11-13).** `settings::change_value` refuses a `theme` that `licence::theme_usable` says no licence covers ("That theme is locked. Add a theme key to use it."), and `with_applied_theme` swaps a saved paid theme that is locked or past its grace for Night in the settings view and in `shell_prefs`, without deleting the saved value, so a key added later brings it back. Paid means every theme but the built-in free ones (`licence::FREE_THEMES`, Night; `licence::is_paid`), so an unknown id is locked too and a new theme needs no list edit; the `PAID_THEMES` constant this once read was removed on 2026-11-23.

**Phone play reaches the PC sooner, and a long silence is reported (2026-11-13).** After a usage round that added sessions (`phone_games::round`), the phone runs `lan_sync::nudge` at once, so it pushes them while Moth is still in front instead of at the next 60 s pass, which only runs while the process lives. A phone that Android froze in the background still waits for the next time Moth is opened; running the Rust core from the WorkManager worker would fix that and is not built. The minute pass used to clear the "Can't reach" problem on every pass and never raise it, because an unreachable peer is only logged. It now calls `note_long_silences`: every paired device not heard from for over 24 hours (`SILENT_AFTER_SECS`, from `sync_peers::roster`) raises `LanDeviceUnreachable` named after the device (`subject_from_detail` returns the detail), and the problem is marked fixed only when none is that silent.

The same exchange as folder sync, over TCP between two devices that hold the same key (SYNC_SPEC).
`install.sync_lan` makes a device listen on port 47210 (read at start-up); `install.sync_peers` is a
list of `host[:port]` entries the 60 s loop connects to. Sync passes do not discover peers; pairing does (mDNS, `pair_discovery.rs`, below).

**Pairing ports.** The pairing listener binds the first free port in `PAIRING_PORTS` (TCP 47800-47809) and only falls back to a random port when all ten are taken, so a firewall can allow it. Discovery needs UDP 5353 (mDNS) inbound too. With a default-deny firewall (NixOS, `ufw`, Windows Defender prompt declined) both pairing directions fail without these: the code never carries an address, so the joiner finds the other device by mDNS and then connects to that port. The website FAQ answers this for users ("Pairing does not find my other device").

- **Refusals reach the person.** A version, key or self-stream refusal (`Fault`, `moth_core::events::lan::fault_of`)
  is recorded as a sync problem, at most once a day per peer (`refusal_due`, `REFUSAL_EVERY_SECS`, keyed by
  `refusal_key`). The dial side cannot tell a wrong key from a closed connection, so it reports "did not
  answer the hello" (`Fault::NoAnswer`). `sync_now` lists each peer's failure.
- **A peer holds more of this device's stream.** `plan_offers` notices it (`peer_holds_more_of_ours`), and the
  device switches to a new id (`device_sync::switch_shared_id`, the A55 path) instead of aborting the whole
  exchange; the pass then continues under the new id. A peer cannot normally hold a device's own id
  (`parse_hello` refuses identical ids); the triggers are a third device or a restored older database.
- **Writer.** `sync_lan_set`, `sync_pick_folder`, `sync_clear_folder`, `sync_show_code` and `sync_enter_code`
  run on the writer queue and refuse during a wipe; `sync_enter_code` can no longer recreate a key after
  Delete all. `sync_now` is not on the queue (long pass) and refuses during a wipe.
- **Auth.** The server sends 16 random bytes; every message in both directions is sealed under the sync
  key with the challenge, direction and a per-direction counter as authenticated data
  (`moth-core/src/events/frame.rs`). A wrong key, a replayed or reordered frame, or a frame echoed back
  fails to open and the connection is dropped. Frames are capped, and reads and writes time out at 15 s.
- **Exchange (protocol 2).** The client's hello carries `proto`, its device, a fresh 16-byte nonce (bound into every later frame's authenticated data, so a recorded conversation does not replay) and a version vector (highest seq held per device). The server answers with its own vector. Each side then sends one sealed chunk for every device the other lacks events of, including devices it only knows through a third (a PC's events reach a phone through the Deck), and a closing message; the server reads the client's chunks before sending its own. The fixed `origin` device is never relayed and a device's own events are never taken back. A peer without `proto` or on another version is refused with a sentence saying which side should update. A v1 peer cannot open v2 frames, so both ends need the update.
  Each side records its local diffs first (`begin`), imports through the same `take_chunk` as folder
  sync, then reconciles (`finish`; remote sets were applied with each chunk). The listener keeps its loaded key until `adopt_key` bumps `key_generation`, and drops a connection when "accept connections" was switched off.
- **Not yet.** Sync passes find peers only from `install.sync_peers`; pairing's mDNS discovery is not used for them. Nothing but sealed frames crosses the wire, so no TLS.
- **The listener blocks in `accept` (Nenad, 2026-11-24).** It used to poll a non-blocking `accept` every 100 ms (10
  wakeups a second while listening is on); now the thread sleeps in a blocking `accept` (`Listening`) and wakes only for
  a connection. To stop it, `Listening::stop` sets the stop flag and connects to the listener's own port on loopback
  (`wake_address`: `0.0.0.0` becomes `127.0.0.1`); the loop checks the flag after every `accept`, so that connection,
  or any other, ends it. This was chosen over shutting the socket from another thread or a self-pipe because it is the
  same std code on Linux, Windows and Android (closing a socket under a blocked `accept` is not defined the same way on
  each, and std offers neither). It cannot hang the exit: the wake connect has a 500 ms timeout (the kernel completes it
  from the listen backlog without the loop's help; only a full backlog could make it wait), and `stop` then waits at most
  1 s for the thread (`JoinHandle::is_finished`) before leaving it to end on its own with a warning in the log, so the
  writer's 3 s exit budget holds. Connections already being served run on their own threads and are not cut by a stop.
- **A re-enable after a stop that timed out (Nenad, 2026-11-25).** The loop's thread owns the `TcpListener`, so the port
  is freed when that thread ends, and until then binding it again fails. A stop that timed out used to drop the thread's
  handle, and turning sync back on before the thread ended failed with "Moth could not listen on port 47210" (the
  thread can lag, for example during the 1 s pause after an `accept` error, or stay in `accept` when the wake connection
  did not land). Now `Listening::stop` answers the listener back when it did not end, and `apply_listening` keeps it in
  `STOPPING`. A re-enable (`bind_freed`) first asks it to stop again (another wake, at most 1 s more), then retries the
  bind every 50 ms while the port is in use, for at most 2 s (`BIND_RETRY_WITHIN`), so the writer queue is held at most
  about 3.5 s. If the port is still taken, the error is as before and the old listener stays in `STOPPING` for the next
  try. With nothing of ours stopping, a port in use fails at once as before (another program on 47210, start-up).
  One difference: the "connections refused" summary line is written at the next connection after its 60 s window
  instead of within 100 ms of it. Measured (thread's voluntary context switches, idle): the old loop 50 wakeups in 5 s,
  the blocking one 0; stop took 11-51 ms before and under 1 ms after.

## Google Drive sync (`drive_sync.rs`)

Hidden behind the Cargo feature `google-drive` (off by default; `drive_sync::ENABLED`): without it there is no row, no connect, no pass and no listener, and the code below does not run in a shipped build (A35). Deferred, not built: a client id injected at build time with PKCE and no secret, resumable uploads or a size-scaled timeout for batches up to 12 MiB, status from the last pass, and ignoring stray redirect requests.

The same chunks as folder sync, kept in the signed-in account's hidden Drive app folder
(`drive.appdata` is the only scope asked for; it cannot see any other file). A file is named
`<device>.chunk-<first>-<last>`; the sync key still encrypts everything, so Google holds ciphertext.

- **Sign-in.** `drive_connect` opens the browser, listens once on `127.0.0.1:<random port>` for the
  redirect, checks `state`, and exchanges the code with PKCE. The refresh token is stored in
  the refresh token kept through `secrets` (keychain, or the sealed store on Android); the access token is fetched fresh for each pass and never kept.
  The grant is refused if the scope came back without `drive.appdata`.
- **OAuth client.** `google_client.json` (Google's download or `{client_id, client_secret}`) is read from
  the data folder; only a debug build also looks in `src-tauri/` beside the source (`drive_sync::client_paths`). It is gitignored. A desktop client's
  secret is not confidential in Google's model, but a released build should embed its own.
- **Pass.** `sync_drive(conn, store, key)` takes a `Store` (list / download / upload), so tests use a
  map and the Google client is a thin layer over it. Upload progress is kept per key `sync_out_drive:<fp>`
  (the transport's base key plus the sync key's fingerprint), separate from the folder transport; an upload
  that succeeded but was not recorded is found by name next time and not repeated. Listing skips any file
  larger than `MAX_CHUNK_BYTES`. Import follows the folder rules: each device's chunks in order, skipping
  those already held, and it stops at a gap or when the pass is paused. A range held in several copies is
  tried copy by copy. A chunk that refuses to open or cannot be read is retried on the next pass; it is
  recorded as a sync problem only if no later chunk of the pass takes its range (`unreadable::standing`).
- **Packing.** After compaction, the pass packs this device's old chunks into pieces and deletes the superseded copies by id (`Store::delete`, `DELETE files/<id>`; a 404 counts as gone). See "Own chunks packed into pieces". `Entry` now carries Drive's `size`, which the packing uses to see a chunk that compaction shrank.
- **Not covered by tests:** the real calls to Google (they need an account); everything around them is.


## Sync in Settings (`device_sync/settings.rs`)

Settings -> Devices shows one `SyncView` (folder, listening and peers, Drive available and
signed in) and every change answers with a fresh one. The page never supplies a path: `sync_pick_folder`
opens the native dialog. `sync_now` runs the folder, Drive and network passes and returns a
`DeviceSyncOutcome`; a way that fails is named in `problems` and the others still run. The key code is
only fetched when the person asks to see it (`sync_show_code`), and `sync_enter_code` replaces the key.

Built: pairing by QR code or typed pairing code (`pairing.rs`, `pairing_app.rs`; nearby devices are found over mDNS by `pair_discovery.rs`); synced-folder detection (`sync_screen::detected_folder`, the first known sync-tool folder in the home folder, never on Android); one sync status screen (`sync_screen.rs`: `get_sync_status`, the folder, the peers via `sync_peers`) with the "Needs your decision" list (`NeedsDecision.tsx`, sessions waiting for a choice counted by `session_twins::count`). Hidden: the Google Drive row. `drive_available` is `drive_sync::ENABLED && load_client(..)`, so without the `google-drive` feature the row is not shown at all (A35); with the feature it also needs an OAuth client. No relay is planned.


## Secrets and the keychain

`moth_core::secrets` is the portable part: a `SecretStore` (get / set / delete by plain name) and
`Layered{primary, fallback}`. Errors have three meanings: `Unavailable` (this store cannot be used),
`Locked` (the store holds the secret but would not give it up: locked keychain, unreadable sealed file; a Keystore key that is gone for good is absent, `OpenError::KeyGone`) and `BadName`. A read looks at the fallback first and moves a copy it finds
over to the primary (so an old owner-only file migrates the first time it is read), then asks the
primary. Only `Locked` from the primary is an error; `Unavailable` reads as "no secret". That
difference matters: reading a locked store as "absent" made `load_or_create_key` invent a new sync key
over the real one, so never "restore" a rule that skips an erroring primary. A set goes to the primary
and clears the other copy; if the primary refuses, the fallback keeps it. A delete clears both and
reports only a `Locked` primary, so sign-out never claims success while the secret is still held.

`src-tauri/src/secrets.rs` is the platform side. Every call takes one process-wide lock, so a
migration cannot race a save. On desktop the primary is the system keychain through the `keyring`
crate (Secret Service / KWallet, Windows Credential Manager; one entry per secret) and the fallback
is an owner-only file (`FileStore`, mode tightened to 0600 when read, temp file `<name>.tmp`). The
keychain is switched on only by `run()`, so tests stay on files. Call sites pass the file path; the
file name is the secret's name. The names kept this way are `secrets::KEPT_IN_KEYCHAIN` (`sync_key`,
`google_token`, `steam_api_key`, `sgdb_api_key`, `igdb_api_key` and the store and connector `*_auth.json` files); "Delete all data"
clears them as well.

- **Entry names (A29).** Entries are service `moth:<id>`, where `<id>` is 32 hex characters in the
  `keychain_id` file of the data folder (made on first use when the keychain is in use, never in
  tests; written to a temporary file, synced and hard-linked into place, so a failed write leaves no empty id file). A damaged id file reads as `Locked` and is never replaced, so a new id cannot hide old
  entries. `Renamed{current, legacy}` reads the new name first, falls back to the old path-based name
  (`moth:<data folder>`), copies a hit across and deletes the old entry. A failing read of the old
  name is `Locked`, never "absent", so `load_or_create_key` cannot make a second sync key. Delete-all
  reads the id first, removes the entries before the wipe, and the wipe keeps `keychain_id` until the end; it is deleted last, and only when no entry was left, so a Delete that stops early or leaves an entry still has the id that names them.
- **Three answers (A30).** `state(name)` is present, absent or locked (`SecretState`). Settings store
  rows and the Drive row say "Unlock your keychain" when locked; sync passes record Locked as a
  problem.
- **Linux (A31, A54).** The keyring error is downcast to `dbus_secret_service::Error`: Locked or
  Prompt is a locked keyring (the save stops, no file copy is written); no default collection or no
  service on the bus is "no keyring", which keeps the owner-only file and shows a notice in Settings >
  Help. Other errors are still tried against the file. `secrets::start` runs a background job
  (`secrets_sweep`) that retries moving leftover plain copies into the keychain and deleting them; a
  copy that cannot be deleted is recorded as a Sync problem naming the secret.
- **Waiting after Locked (A52).** `moth_core::secrets::LockBackoff` (time is an argument) makes
  background passes (folder, LAN, Drive, an inbound LAN connection that needs the key) leave the
  keychain alone for an hour after a Locked answer. User actions ask at once. On desktop only an answer from the keychain itself (a secret read or a write that succeeded)
  clears the wait; a read of an absent name or one served from the plain fallback does not, and a Locked answer from the move attempt starts it. On Android any successful call clears it. State lives in `KEYCHAIN_NOTES`.
- **Delete-all report (A53).** `remove_all` returns the entry names it could not remove;
  `DeleteResult.keychain_left` carries them and the done screen lists them.
- **Epic on Windows (A49).** Epic saves only `refresh_token`, `refresh_expires_at` and `account_id`
  (`slim_epic_auth`) so it fits Credential Manager; the access token is fetched fresh. At start
  `shrink_epic` rewrites a stored reply larger than 2,000 bytes from its refresh token, silently. A
  keychain refusing a write for a reason other than a lock is logged once per name.
- **macOS (A50).** Dropped; the classifier's macOS arm is untouched.

On Android the primary is `SealedFiles`: each secret is encrypted by the Keystore (AES-GCM, alias
`moth_secrets`, through the plugin's `sealSecret` / `openSecret`) into `<name>.sealed`. A sealed file
that cannot be read or opened, or one that exists before the plugin has registered its sealer, is
`Locked`. The plain-file fallback refuses to write there (`PLAIN_FILES`), so a failed seal is a save
error and never a plaintext copy; old plaintext files are still read and sealed. `*.sealed` files are
Moth's own in "Delete all data". `secret_file::save_atomically` writes all of these (temp file, then
rename, owner-only).

## Phone usage (`phone_usage.rs`)

`moth_core::phone_usage::fold` turns foreground events into sessions: events of packages that are not
mapped to a game are dropped first, so nothing about other apps is kept; gaps up to a minute inside
play are merged; blinks under ten seconds are dropped; a session still open is left for the next read
(`next_since_ms` points at its start). `import` here records each finished session once (matched by
start instant, appid and source `android_usage`) as `Phone`, `Measured`. Each instant is stamped RFC 3339 with the offset in force
then (`phone_usage::Zone`; `SystemZone` is the device's own, tests pass a fixed or daylight-saving zone), because the session
list reads only RFC 3339 starts. A session already recorded is matched by its parsed start, not its text; a later end for the
same start amends the row (`session_events::amend`) unless the person edited it. `repair_naive_stamps` runs at the start of every
import and rewrites rows an older version wrote as a bare local time (read at the offset the zone gives for that wall time) through
`amend`, so synced devices get the readable stamp too; it only touches rows whose event id belongs to this install's
device or pre-log stream, never rows synced from another phone. `UsageProvider` is the seam: `android_bridge::AndroidUsage`
(UsageStatsManager through the Kotlin plugin) implements it and tests use a fake. The plugin-row mapping (`usage_kind`,
`to_events`) and `dedupe_apps` (one entry per package, first kept) live in `moth_core::phone_usage`. Still open: where the
package -> game map comes from (INGESTION Q3 / the community game database); the user maps packages by hand today.

A new phone session that overlaps a session of another source for the same game (a Moth timer, finished or still running; a row with no readable end is ignored) has only its uncovered parts recorded (`moth_core::phone_usage::outside_recorded`; a session fully covered counts in `skipped_overlap` in the import log). A part is known when any phone row of that game overlaps it, so a repeat read after the other rows changed adds no second row; only the row starting at the part's start is extended.

## Found on this phone (`phone_games.rs`, `moth_core::phone_match`)

The Library row "Found on this phone · N" and its sheet ("Games on this phone"). Data side only; the components are the designer's.

- **Views and commands.** `get_phone_found -> PhoneFoundView {available, usage_access, count, count_label, apps: PhoneFoundApp[], dismissed: PhoneApp[]}`; `add_phone_games(items: PhoneAddItem[]) -> PhoneAddResult {joined, created, failed, toast, found, library}`; `dismiss_phone_apps(packages)` and `restore_phone_apps(packages)` answer a `PhoneFoundView`. `PhoneAddItem {package, label, choice}` with `choice` = `{kind:"same_game", appid}` or `{kind:"new_game"}`. `getPhoneGames`, `setPhoneGame`, `removePhoneGame` and `addGame` are unchanged.
- **Count** = apps that are not mapped, not dismissed and guessed to be games. Non-games stay in `apps` unticked.
- **Matching** is `moth_core::phone_match::normalise_title` (case, punctuation, TM/R, accents, a leading "the", trailing "Mobile"/"Android"/"<x> Edition", Roman numerals) and an exact normalised compare, so "Hollow Knight" never matches "Hollow Knight: Silksong". Candidates are every game in the library (canonical copy first; the first of two same-named games wins).
- **Adding.** `same_game` maps the package to that appid, so phone sessions (device "Phone") and PC sessions of the appid are one game with two devices. `new_game` creates (or reuses by name) a local game, then maps the package. Each item succeeds or fails alone (`failed[].reason`). No undo token: the answer is the refreshed Library.
- **Privacy.** Week hours are read from the usage provider only for apps guessed to be games, held in memory and never stored.
- **Sync.** `phone_games` and the new `phone_dismissed` table are device-local; neither syncs. The phone's sessions do sync like any other.
- **Library flags.** `phone_play` on `LibraryGame`/`LibraryTile` (a session on device "Phone", a mapped package, or an Android store copy) and `LibraryView.phone` (the "This phone" chip, key `phone`).
- **Library tile strip.** `LibraryTile.stores` is the store of each copy in the group (`stores_of`), plus a `"Google Play"` segment (`moth_core::stores::GOOGLE_PLAY`, the id the frontend's `orderStores`/`brandColor` already know) when any copy is a `phone_games` target (`WorldData.phone_paired`). A game on the phone with an unmapped package has no such segment until the person links it in Settings > Found on this phone; Moth never guesses a package mapping. Copies that share a name or an identity are already one tile (`build_groups`), so Zenless Zone Zero's `local:` and `epic:` rows are one tile with Epic and Local, and Google Play joins them once `com.HoYoverse.Nap` is mapped.
- **Wording.** Devices are the Moth installs connected to the app; Stores (the Year tab labelled "Stores", id `platforms`) are where the game comes from: Steam, GOG, Epic, Google Play (Android), PlayStation, Xbox, Switch or Other ("Local games" is now part of Other). The devices data is served as `platforms.devices` and `time.devices` (one shape, `PlatformsDevices`, titled "Where you played").

## Phone timer notification (`phone_timer.rs`, `moth_core::phone_timer`)

`decide` (pure) turns the running timer and whether "Still playing?" was already asked into what to show: an
ongoing notification (id 7101) with the game and minutes, plus one question (id 7102) once the timer passes
`STILL_PLAYING_SECS` (3 h). The Android loop re-reads `live::read_state` every 60 s; on desktop `start` does
nothing. Each tick is the pure `step(memory, shown, session) -> Plan` (compiled on every target and tested); the Android loop only applies the plan. Both ids are removed when the timer stops, and only once, not on every tick. When the running session is not the one `asked` for, id 7102 alone is removed. The memory (`on_screen`, `asked`) is cleared by `removed` only after `remove_active` returned Ok, so a failed removal is retried on the next tick. The loop starts with `on_screen = true`, so the first tick without a timer also cancels a notification an earlier process left behind. `Memory::at_start()` also sets `asked` to `Some("")` (a question may be on screen), so the first tick removes id 7102 once unless it matches the running session (tested directly). `Remove::ids()` is empty for `Nothing` and the loop skips the call then, because the plugin's `remove_active` with an empty list cancels every notification (tested).

The ongoing line (7101) is re-posted every tick, and the plugin dismisses and re-notifies on each post; `silent()` has no effect on Android. So the loop first creates a separate channel `running_timer` (`Importance::Low`, no sound or vibration) and posts 7101 on it with `channel_id`; 7102 stays on the default channel so the question still sounds. Open ask: on Android 7.x (API 24-25) notification channels do not exist, so the per-minute sound may remain there.

## Phone-only paths

- **Share**: `share_with_system` writes the PNG under `app_cache_dir()/share/` (the Kotlin plugin only serves
  files inside `cacheDir/share`) and opens the system chooser; any other platform answers `unsupported` and the
  frontend falls back to Web Share, then Save.
- **Play**: on Android `play_game` launches the mapped package (`android_bridge::launch_app`); an unmapped game
  starts the timer.
- **Store sign-in**: the Settings view turns `login_window` stores (GOG, Epic) into `code_paste` rows
  (`StoresSection::paste_code_only`), since a phone cannot host the secondary login window. `open_store_login`
  opens the store's own sign-in address in the system browser; the code comes back through `connect_store`.


## Developer log (A78a)

`moth-core/src/diag_log.rs` (pure) builds the line, `src-tauri/src/diag.rs` holds the state, `app_log.rs` installs the file logger.

- Line: `2026-10-21T09:15:03.482Z INFO [moth_lib::device_sync] dev=1a2b3c4d run=k3j9x0 op=sync7 test=W5 message`. Only the message is scrubbed; the prefix is ours. Ids are 8 characters on purpose, because `scrub` removes 32-character tokens.
- `dev` is the short device id (set by `session_events::device_id` and `guard_own_id`), `run` is one id per launch, `op` is a thread-local guard from `diag::op(kind)` (sync, fetch, import) and nests, `test` is the label from Settings -> Help -> Testing.
- Info and above always reach the file. Debug passes only for `moth_lib` targets while the developer switch is on or a label is set (`app_log::wanted`). Hot paths guard their debug calls with `diag::debug_on()`.
- The switch and label live in `logs/diagnostics.json`, on this device only. Mark writes `mark note="..."`.
- The sync trace for reports takes lines whose target has a whole `::` segment from `device_sync`, `lan_sync`, `drive_sync`, `set_events`, `session_events`, `console_events`, `needs_repair`, `prefs_rows`. The store-sync module `sync` is not in the list.
- Never in the log: secret values, command lines, query strings, tokens, peer addresses. `diag::leak_tests` seeds every secret name and runs a sync pass, connector fetches and a phone import, then searches the raw file.
- Android lines (P16): plugin answers carry a `log` array of `LEVEL|area|message` that `android_bridge::call` hands to `android_log::relay`, which writes them as `android <area> <message>`. The WorkManager job, which runs while Rust is down, appends `epoch_ms|LEVEL|area|message` to `logs/android-pending.log` (the path arrives in `watchPackages` and are kept in the `moth_usage` prefs); `android_log::fold_pending` logs those lines at the next start with `android_at=` and deletes the file. The Kotlin is not compiled and has not run on a device.
- Not built yet: route and IPC lines, events emits-per-minute and skew-per-peer lines, the "game not matched" line.

## Test this device and the developer export

- **Test this device** (Settings > Help, for everyone). `moth-core/src/self_check.rs` holds the pure part: `CheckStatus` (pass, warn, fail), `CheckLine` with a reason, the six groups, thresholds (free disk below 100 MB fails, below 500 MB warns; a background run older than 3 hours warns) and the wording. `check_device.rs` gathers: core (open, schema version, `quick_check`, needs-repair, `session_events::verify` and `set_events::drift` diffs, free disk), secrets (a throwaway round trip through the active backend, then each name in `KEPT_IN_KEYCHAIN` present, absent or locked through `secrets::state`; a locked answer reads "Unlock your keychain"), sync (key fingerprint, heads per device, last pass per transport from `device_sync::last_pass`, folder reachable and writable by permission bits, LAN listener address), desktop (focus and idle backend as the watcher published them, watcher restarts, launcher-follow) or Android (`deviceState` from the plugin: usage access, oldest usage event, battery exemption, notifications, Keystore kind, last background run; plus mapped packages and last import).
- The check only reads and writes no events. It runs as the registered task `self_check` (`Tasks::enter`), refuses while Wiping, and checks the flag between groups. Connector online calls (a token check and one light call each for Steam, GOG and Epic) run only from the second button ("Test stores too"); itch and Xbox show a pass line saying there is no light call yet. The page's words: title "Test this device", buttons "Run test" / "Test stores too" (busy label "Testing…"), group "Stores (online)", lines "Store: {}", summary `{} · OK: {} · Warning: {} · Failed: {}` (plus `· stores tested` after an online run); the frontend marks a warn line "Warning". Before recording starts, the focus and idle lines read "recording hasn't started yet". GOG and Epic refresh their token, as a sync does. Reasons have the data folder replaced by `<data>` and go through `scrub`. The last result is in memory and in `logs/self-check.json`.
- **Developer export** (Settings > Help > Testing, behind the developer switch). `moth_core::dev_export` builds `report.json` (the A77a bundle plus `sessions_recent`, `library`, `platform_state`, `device_heads`, `verify` and `set_drift` capped at 50, the last check) and `archive` packs it with every `*.log` file into one zip (`zip_store`, stored entries, no dependency), dropping the oldest log first above 20 MB. Titles and appids stay unless the switch is off; then the full scrub context also removes them from sessions, library and log lines. The file is `moth-dev-<device>-<platform>-<yyyymmdd-hhmm>.zip`. `dev_export_gather::export_developer_bundle` builds it in `spawn_blocking` under the task `dev_export`; a computer opens a save dialog, Android writes it to `app_cache_dir()/share` and `shareFile` opens the share sheet through the FileProvider. Nothing is posted.
- `diag::leak_tests` runs the check and both export variants, unzips them and searches every entry and the raw log for the planted markers.

## Release log file (`app_log.rs`)

`tauri-plugin-log` is installed in every build, after the single-instance claim, writing
`<data folder>/logs/moth*.log` (Info level, 1 MiB per file, three files kept; `hyper`, `reqwest`,
`rustls`, `tao` and `wry` at Warn). Debug builds also print to stdout. Every line goes through
`moth_core::problem_report::scrub` (home folder shortened, tokens, e-mail addresses and URL query strings
removed) before it is written, so a token that reaches a `log::` call is not stored. The sync warnings,
the keychain failure during delete-all and the open-time messages below are now readable after the fact.
Names of games are not scrubbed (the log has no list of them); log calls should not format them.

## Degraded open (`needs_repair.rs`, `db.rs`)

When a migration step that moves a table into the event log (`session_events`, `console_events`,
`set_events`) finds that the log does not reproduce the table, it returns a typed `Mismatch` (each step
changes nothing in that case: its transaction is dropped). `db::init` passes each step through
`needs_repair::degrade_on_mismatch`: the mismatch is logged, recorded as a sync problem (first five
lines of the differences) and the database path is flagged; the open then succeeds, so reads, local
edits, the watcher and every command keep working. Any other error (a locked file, an I/O failure) still
fails the open and is retried. The flag lives until restart (the next open tries the step again) and
makes `device_sync::begin` refuse, which pauses folder, Drive and LAN sync. Not built: the "data needs
repair" notice and the "send report" action in the UI (wording and flow are a product call); the problem
shows up in the problems list meanwhile.

## Wipe guard in `db::open`

`delete_all::delete_everything` calls `db::refuse_opens(<data>/moth.sqlite3)` right after the safety
backup succeeds. From then on `db::open` on that file fails with "Moth is deleting its data" until
restart, so a loop that was already running cannot recreate the schema or write into the folder while it
is wiped. If the backup fails, nothing is set and the app resumes. The full worker registry (pausing and
joining every loop, register A22) is not part of this guard.

### Hand-added games and imported hours sync

An `imported_hours` value from another device must be a number of hours in range (`hours_ok`), a source and a date (the date is any text); a merge sums the hours rounded to two decimals; anything else is dropped on apply (the next pass records this device's row, or its removal, over the bad value) and `write_listed` refuses it and `imported_hours::load_all` skips a row it cannot read, so one bad peer value cannot break the views or an import.

Every synced row is compared with the log after a JSON round trip, so a stored number that reads back slightly different (an old v16 sum) is recorded once, not every pass. A restore writes every name it adds as a seed (a bare id is only a guess); for a game it restores sessions for, when the log's latest entry is a removal the row also goes into the table so the sessions keep a card, and the next pass records it.

`local_games` (every row except `emu:`, which stay on the device that found them) and `imported_hours` are
`set_events::LISTS` entries, so they travel like the other lists: every write goes through `set_events::put`
(`repo::insert_local_game(s)`, `rename_local_game`, `drop_local_game`, `imported_hours::upsert`/`restore`), never
direct SQL. `local_games` is unprofiled (key: appid, value: name); `imported_hours` is profiled (key: appid,
value: `[hours, source, imported_at]`). Wishlist placeholder rows (`gog:`/`epic:`/numeric ids) are ordinary
`local_games` rows and sync with them.

`shared_games` (schema step 18; key: appid, value: name, unprofiled) is the list that carries the store libraries to a device with no
store connector (the phone). Store sync rebuilds `owned_games` per device from its own connectors (`repo::replace_owned_games`), and
`owned_games` itself is never synced, so a mirror is what travels: `replace_owned_games` (and the PlayStation sync, which writes
`owned_games` directly) calls `repo::mirror_shared_games` in the same transaction. It writes the account's current games by name and
deletes a game the account held before that no account owns now. Rows adopted from other devices are never in that "held before"
set, so a store read never removes them, and nothing else writes the table directly: the periodic `sync_lists` records the mirror's
diff like any other list. A row a peer sent is written by the apply path, which makes it equal to the log, so it is not recorded
back as a removal. Readers (`merged_owned`, `known_appids`, `art_games`, `game_known`, `game_name`, import matching) use
`repo::load_shared_only_games`: shared rows whose appid is in no `owned_games` row, carrying the store's lifetime minutes the owner's
device mirrored (see "Shared minutes" below), so an owned game keeps its own name and minutes. The list is in `ADOPTED`, so
a device that updates later takes in the rows the log already holds before recording its own. Known limit: when a store drops a
game this device had adopted from a peer and also owned, the row leaves the list until the peer's next read writes it again.

**Shared minutes** (schema step 20; `shared_games.minutes`, synced as the separate list `shared_minutes`, key: appid, value: whole
minutes, unprofiled, in `ADOPTED`). A device with no store connector had a catalog-only game at 0 minutes, so its totals fell short of
the PC's. `mirror_shared_games` now writes the largest `owned_games.playtime_minutes` of the appid next to the name and keeps it with
`MAX`, so the number never goes down; the apply path (`write_shared_minutes`) is `MAX` too, a smaller value from a peer changes nothing
and a value for a game whose `shared_games` row has not arrived waits (`Outcome::Waiting`, like `session_checks`). Removing a game
removes the `shared_games` row, never a `shared_minutes` event. It is a separate list, not a second value in `shared_games`, because an
older build reads a one-value list as a scalar and would misread a new shape. Step 20 adds the column (the creation scripts include it,
so a new file skips the `ALTER`) and fills it from `owned_games`. `load_shared_only_games` returns `(name, minutes)`, and
`merged_owned`, `known_games` (import matching: a game with minutes counts as store-reported) and `art_games` read it.

**Phone play and totals.** A store's lifetime hours cannot hold what was played on the phone: those sessions (device `Phone`, written by
`phone_usage`; `moth_core::devices::is_phone_play`) are added on top of the store total by `data_io::played_hours`' fourth argument
`phone_hours`, fed from `views::compute_games_in` and so shared by Library, the card, Year, Tonight, onboarding, `fill_hours` and the
choice-placed checks (all read `group_played_hours` of the cards). Hours placed to cover a store's count (sources `store-hours` and
`store-check`, kind untracked) on the phone are not phone play. Placement (`placement::Loaded.recorded`) and the world's store-hours
check (`world::store_hours_rows`) leave phone play out of what could explain a store total, so it is never offered as a "placed against
recorded" question. Fix still works: `library_ops::fix_hours` stores the difference from the card's `played_hours`, which now includes
the phone. Known limit: Steam Link or a remote-play session on the phone is also on the PC, so it can count twice (the PC watcher's
session is inside the store total, the phone's usage is added again).

**Phone play from before Moth.** `UsageStatsManager.queryEvents` keeps only days, so a game played on the phone for months would
start at 0 h. After each import round `phone_usage::record_baselines` gives every mapped game that has no `imported_hours` row
yet one number: the plugin's `usageTotals` (Kotlin `UsageOutbox.totals`: `queryUsageStats` over yearly, monthly, weekly and daily
buckets from 0 to now, summed per package and interval) returns the phone's own foreground totals, Rust takes the largest
interval per package (a coarser one keeps more history; two packages of one game add), subtracts the minutes of the game's
`android_usage` sessions Moth already holds, and stores the rest with source `phone` (`imported_hours::PHONE_SOURCE`). Baseline plus
Moth's own sessions is the phone's lifetime, counted once; the row is written once and never recomputed. It goes through the log
like other imported hours, so the PC shows it too. `views::compute_games_in` adds it to both the session hours and the phone hours
(`imported_hours::load_phone_baseline`), so a game with a store total gets store + phone and one without gets sessions + baseline;
`load_spreadsheet` keeps it out of the spreadsheet `imported_hours` that a store total drops. No schema change: the source column
tells the two apart. Caveats: no day information (it appears in totals only, never in Year or the day lists); Android keeps
yearly buckets for a limited number of years and some devices return less or nothing, in which case no row is written and the next
round tries again; the yearly total can lag the event stream by a flush, so the leftover is clamped at 0; a game that already has
a spreadsheet or backup number keeps it and gets no baseline; a CSV import over a game's phone row replaces it; a session
the person deleted is not subtracted, and play covered by another source's session (a timer) is counted in both; a second package
mapped to a game after its row was written is not added. Needs a device to verify: the Kotlin was not compiled in a test.

First run on an upgraded file: `adopt_new_lists` (marker table `set_adopted`; called from schema step 17 and from `set_events::migrate` on a fresh file) applies the log's
rows for these two lists into the tables before `sync_lists` records anything. Without that, a device that
updates after its peer would record the peer's rows as removals it never made, and an older build could
do the same through the removal path. Rows the table has and the log lacks stay and are recorded afterwards; a row whose latest log event is a removal is deleted from the table instead of being recorded again.

Undo of an import uses `put_unless_changed_elsewhere`: a number another device changed since is left alone.

Merging aliases: `merge::fold_tables` skips the synced tables on the receiver (`only_local`), because the log
carries them; `imported_hours` is in `SYNCED` with `Home::Key(0)` and sums element 0. `local_games` alias rows
are dropped through `drop_local_game` so the removal is logged. Test this device's drift now includes both lists.

Merged aliases are hidden: `set_events::hidden_aliases` (links in the applied link table whose merge flag is explicitly true,
excluding self-links) keeps their `local_games` rows out of the list, refuses them in `write_row` and skips
them in `insert_local_games`. A link with no merge flag (made before flags existed) and a "Same game as" copy
are not merged aliases and keep their names. `held_aliases` (the link table, row still present) lets
`apply_remote_in` delete a row whose link turned merged later. `put_identity_stamped` writes the link's removal
before the flag's, so a chunk boundary between them never leaves a link without its flag.
The receiver never drops an alias's `local_games` row in `fold_tables` (only the device that merges does, and logs it); a flagged alias's row is removed by the held-alias delete, and an old unflagged `local:` link keeps its name. Adoption keeps a removed game that this device has sessions for. Adding by the name of a hidden alias (the Add game box, its Wishlist branch, and the pending-match "new game" answer) is refused as already in the Library; a CSV row of that name still registers under the alias (noted in the log).
The apply path, like adoption, keeps a removed game this device has sessions for; the next pass records it again once, so the remover gets the name back. Held-alias rows are deleted whatever the log holds. The merging device (`fold_tables`) gives the main game the alias's name through the log when the main game has no `local_games` row, so a device without the store copy still has a card (store names win in `merged_owned`); it cannot do that for an `emu:` main game, whose name never leaves the device that found it. A device that receives a flagged merge from an older build (no name row for the main game) does the same when it deletes the alias row: at step 17 or on apply, `unnamed_main_games` copies the alias's name onto the main game when the main game has no row and the log holds no name for it (`name_main_games` writes it after the deletes). The receiver's copy of the name is recorded as an unchosen seed (wall time 0), and adoption leaves a table row alone when the log holds only such a seed for it, so the merging device's own name for the main game beats the guess. A main game whose name row the log ever held (even one since removed) is not named again. The check is on the exact key (`has_events_for`), so a main game whose id starts another game's id (`local:portal` and `local:portal-goty`) is still named. A seed is not replaced by a title a later lookup finds; the person can rename the game. Adoption never deletes an `emu:` row for a removal in the log (only the reverted build 9310c92c logged those).

## Schema version (`schema.rs`)

The database file carries `PRAGMA user_version`. `schema::VERSION` is what this build writes (31).
`schema::migrate` is the only place the schema is assembled: step 1 is the old idempotent bundle
(base `schema.sql`, `added_tables.sql`, the `ensure_column` additions, the v20 tables and the history
moves), step 2 drops the retired `events`, `derivation_rule_versions`, `derivation_rules_meta` and
`devices` tables, makes sure the profile and prefs rows exist, and records the version. Step 3 adds `set_extras` and `set_unapplied` (P7). Step 5 adds `event_held` (P8). Step 4 adds the event-log indexes, `event_log.basis` and `set_latest`, and fills them from the existing log (P10). Step 7 moves the old history into its own stream (P9). Step 9 adds `removed_play` (spans of removed live sessions, see Stop sticks), so a file from this build is read-only for an older one. Step 8 only records the number: this build compacts the event log (P10), and an older build must not open a log with holes for writing. Step 13 adds `read_at` and `measured` to `library_snapshot_games` (each snapshot game row records the exact read time and whether that read carried its minutes; old rows keep a NULL time and `measured` 1; step 13 shipped without anything else). Step 14 gives every snapshot day that has game rows but no header one back and adds the index `library_snapshot_games_first_listing` the store-hours check reads through. `repo::first_seen_days` (Owned since, the Hidden gems pick) reads it too: one seek per game and `measured` value instead of a `GROUP BY` over every snapshot row (about 100 ms to 10 ms for 1,500 games over 365 days, in a plain SQLite check), so the cost no longer grows with the number of snapshot days. Step 15 rebuilds `lost_play` with `AUTOINCREMENT` (rows and ids kept; a file that already has it is left alone), so the id of a deleted row is never given to a later row and an answer cannot attach to a new one. Step 16 rebuilds `store_deltas` with `status` in its key so one key can hold a placed and a Not play answer (rows kept). Step 17 adds `set_adopted` (see Hand-added games and imported hours sync). Step 10 adds `lost_play`, step 11 `hidden_rules` and step 12 runs the `CREATE TABLE IF NOT EXISTS` statements frozen in `schema_step12.rs` (a copy of `schema_v20::NEW_TABLES` as it was when step 12 shipped, so a later edit of `NEW_TABLES` cannot change what step 12 does), because ten tables of the remembered-choices work (`choice_questions`, `auto_choices`, `placement_kept`, `stream_kept`, `psn_cap_answers`, `csv_settled`, `launcher_wrote`, `launcher_kept`, `folder_settled`, `choice_rules`) were added to that bundle after versions began and so never reached a file that step 1 had already passed. A new table is always a new numbered step; neither `NEW_TABLES` nor `schema_step12.rs` is where one goes. Step 22 adds `hltb_times.source` (no value is HowLongToBeat, `igdb` is IGDB; see "IGDB after HowLongToBeat, then the person"). Step 25 adds `prefs_wishlist_added` (the day a game went on the wishlist, synced; rows already on the wishlist are dated by the next load, see "Store wishlists"). New schema
changes are new numbered steps after these; never edit a step that has shipped.
Step 27 adds `sessions.recovered`, `clock_off` and `clock_kept`. Moth 0.1.4 added them only inside step 1,
which a file already at version 26 never runs, so every library from 0.1.3 failed to read its sessions
(2026-12-17, release withdrawn). A file made new by 0.1.4 is at 26 with the columns, so the step adds only
what is missing. It then refreshes the sessions whose events carry a label (`backfill_labels`): an older Moth keeps
those fields in its log but had no columns for them. It also adds `unofficial_state.retry_at` (0.1.2),
`sign_in_expired` (0.1.3) and `phone_dismissed`, which had been added to step 1 the same way: a library from before
them failed on Library, Plan and Stats once an experimental store was on. Step 28 adds the index `owned_games_appid` on `owned_games (appid)`. Step 29 adds `pending_match_runs` and backfills active runs from `pending_matches`. Step 30 adds `hltb_times.hltb_id` and `hltb_times.checked_at` so HLTB refreshes can hit `/game/<id>` directly and track staleness. Step 31 adds `hltb_times.igdb_checked_at` and `hltb_times.gog_checked_at`, when IGDB and GOG's store page last answered for the game. `the_tables_change_only_together_with_the_version` fails when a table or column changes
without a new version.

- A file whose version is above `VERSION` is a file a newer Moth made. `db::open` opens it with
  `query_only` and without `init`, records one problem the first time, and `db::is_newer_file(path)`
  reports it. Nothing in it is changed, so a downgrade cannot damage newer data.
- Step 1 does not record version 1 when `needs_repair` is set by a degraded history move, so the
  next open tries again. A degraded open still makes sure the identity rows exist.
- Step 2 takes a backup (`schema_v20::backup_before_migration`, label `pre-schema-2`) first, only
  when one of the dropped tables holds rows, and removes the unread `<data>/events/` JSONL folder.
- The old stats tables (`sessions`-era `prefs_*` and similar) are not dropped: they stay as the
  backup the stats migration promised for two releases.
- The `install` key/value table exists (created in `session_events.rs`) and compaction keeps its marks there; no `min_reader_version` is stored in it yet.
- Upgrade tests (`schema_upgrade_tests.rs`): one realistic current file (hundreds of games, snapshot rows, sessions, settings and list rows) is turned back into the shape of each version 1..27 by undoing the steps newest first, then migrated; every table, column, index and row must match the original (only `hltb_times.source`, which older shapes lack, comes back empty). A file from before versions existed keeps its games, sessions and lists. Re-running any step on an already-migrated file (a crash after its statements, before its number) changes nothing. A step that fails inside its `db::write` (forced by a trigger) leaves the old number and none of its statements, and the next open finishes it; `db::open` returns that error instead of a connection to a half-migrated file. Step 13 runs without a write: a crash between its two columns is finished by the next open.

## Event log compaction (P10 slice 1, `compaction.rs`)

`compaction::run_if_due(conn, now_ms)` shrinks the local `event_log` once a day (install key `log_compacted_at`; a record in the future counts as due). The rules are in `moth-core/src/events/README.md` ("Compaction"); this module finds the candidates and applies them.

- **Candidates.** Set keys with more than two sets older than the window, and the targets of old Reverted events whose `SessionRecorded` has no `basis`. Groups load through `session_events::load_group` (the events about a target plus the controls aimed at them), go through the pure plan, and are deleted by `(device, seq)`, about 200 groups per `db::write`.
- **Protected ids.** The highest seq of every device in the log, and the targets of controls still held in `event_held`, are passed to the plan so they are never removed. That keeps the next own seq, `have_up_to` and `event_log_heads` unchanged.
- **The mark.** Each batch also writes `log_compacted_through:<device>` for this install's own id and its pre-log stream, in the same transaction as the delete. `shared_id::differs_from_log` takes it: an own chunk event missing from the log at or below the mark is a hole compaction made, not another install writing under this id; a stamp mismatch, or a missing seq above the mark, still is.
- **`set_latest`** is not touched: the newest set of every key stays, so the cache equals a rebuild (tested).
- **Where it runs.** At the end of the folder and Drive passes, after the imports and before `finish`, and from the 60 s folder tick when no folder is chosen (it takes a pass turn through `begin` first). A failure is logged and never fails the pass. The LAN pass does not compact by itself (the tick covers a LAN-only device).
- **Stopping.** Every pass entry takes a `stop` question (`sync_folder_until`, `sync_drive_until`, `run_if_chosen`, `run_if_connected`): the 60 s and 120 s loops pass `Work::cancelled`, `sync_now` passes the wipe flag. Compaction asks it before each batch; a stopped run keeps the batches it committed, is not recorded as done and goes on at the next pass, so delete-all (which pauses the loops, then takes the pass lock) waits for one batch at most, not the whole run (test `delete_all_waits_only_for_the_batch_in_hand_and_the_log_stays_whole`).
- **A killed process.** `a_process_killed_in_the_middle_of_a_batch_keeps_the_batches_before_it_and_the_next_run_finishes` runs the test binary again as a child (`killed_compaction_child`, ignored on its own), which exits inside a batch's write through `tests::crash_point`, a `#[cfg(test)]` call after each delete in `remove_batch`. The file opens clean, holds only whole batches with their marks, and the next run removes the rest once. The packing side's crash points (inside the piece's write, after any number of removals, before the run is recorded) are `a_crash_at_any_step_of_packing_is_finished_by_the_next_run_with_every_kept_event_on_disk_once` in `src/sync/repack_tests.rs`.

## Own chunks packed into pieces (P10 slices 2-3, `repack.rs`)

The shared place holds one chunk per pass that had something new, so a device's folder (or its Drive files) grew by tens of files a day for as long as it was used, every pass listed all of them, and a new or far-behind device read and applied them one by one. After the local compaction, the same pass packs this device's own old chunks into a few large ones ("pieces"): its snapshot there. Design and reasoning: register A14, "Compaction design"; the plan is `moth_core::events::repack`.

- **What a piece is.** An ordinary chunk (format 1) named by the range it replaces, sealed from what the local log still holds of that range, so it carries exactly what compaction kept. Format 1 always allowed holes in a range, so every reader, old or new, takes a piece like any chunk: in name order, skipping what it holds, starting any chunk that begins inside what it holds. Nothing in the format, the LAN protocol or the schema changed.
- **Which chunks.** Only this device's own stream (not the pre-log stream, which is sent once), and only chunks that are at most the export position under the current code, already compared with the log by the own-id check (`compared_up_to`, the `own_verified@<transport>:<fp>` mark), and settled: the region ends before the first own event dated in the last seven days (`SETTLE_MS`), so a peer that syncs weekly never re-reads a piece. The listed names must tile from seq 1 (the widest name at each start that ends within the limit; a gap ends the region, and a name that starts inside a taken one is a leftover, below).
- **How they pack.** A chunk holding at least 1 MiB of surviving events, and not more than a quarter larger on disk than that (plus 4 KiB), is settled and left alone; the others are grouped in order up to 2 MiB; a group of two or more chunks, or one shrunk chunk, becomes one piece. Only the newest partial piece is written again as more chunks settle, so a day's packing writes at most about 2 MiB, and a second plan over the result is empty (tested in `moth-core`).
- **Replacing.** The piece is written first (folder: temp file, fsync, rename; Drive: upload), then every listed own name inside its range is removed (folder: the plain files, never the name the rename just replaced; Drive: every copy, by id, through the new `Store::delete`). A removal that fails (a locked file, a crash between the write and the removals) leaves a redundant name inside the piece, and readers take each event once. The next run takes the piece as the region's name at that start, so packing goes on, and removes such a leftover only after reading a listed copy of the covering piece back: it must open as this device's range under this code (the check every reader makes) and hold, within the leftover's range, exactly the leftover's events less those compaction removed from the log (at or below the mark and no longer in it). Any other difference (an event above the mark, or one the log still holds, missing from the piece; an event in the piece the leftover lacks) keeps the leftover, logs a line and leaves it to the next run. Cleaning up leftovers is new behaviour: before it, a leftover in the middle of a piece's range was never removed, and one at its start stopped packing for good. It only ever removes a file whose events a written piece, read back, already covers fully. A peer that never had the compacted events converges through the piece alone (tests `a_leftover_holding_an_event_above_the_compaction_mark_that_its_piece_lacks_stays_and_is_logged`, `a_leftover_whose_missing_events_were_compacted_goes_and_a_peer_that_never_had_them_converges_from_the_piece`). Names outside the region, other devices' files and anything that is not a plain file are never touched.
- **When.** Inside the folder and Drive passes, after compaction, once a day per transport and code (`own_repacked_at@<transport>:<fp>`). At most eight pieces per run (`MAX_PIECES_PER_RUN`) and `stop` is asked before each; a run that hits either is not recorded as done and the next pass goes on. A failure is logged and never fails the pass. The LAN pass has no files to pack.
- **Lagging and new devices.** A device away for any time caps compaction at its last contact (`safe_now`), and a piece never holds less than the local log, so it loses nothing; a new or far-behind device reads a few pieces instead of thousands of chunks and runs `apply_remote` once per piece instead of once per chunk (numbers in docs/PERFORMANCE.md, "Pass eight").
- **Older builds.** They read pieces as chunks and never delete; their own uncompacted streams are skipped as held by compacted devices and fold to the same answers on fresh ones (test `an_older_build_reading_only_chunk_format_one_folds_the_pieces_to_the_same_answers`).
- **Tests.** `src/sync/repack_tests.rs` (three devices with one compacting, a device far behind, an older reader, a failed removal, removals that failed for the first or a middle chunk only, a crash before the first removal, a piece that does not hold the leftover's events, an older reader and a peer that already has the leftover, recent and stopped runs, chunks not yet compared) and `drive_sync::tests::on_drive_old_chunks_become_one_piece_every_copy_goes_and_a_new_device_reads_it`. Bench: `examples/compaction_bench.rs`.
- **Honest limits.** On a folder, a piece written over an earlier code's same-named file, or an earlier code's chunks inside a piece's range, are gone for that earlier group, as with a re-export; going back to that code reseals the range by the daily sweep. Console polls and snapshots are never compacted, so they are the part of the log that still grows with time (about six polls a day per PlayStation, Xbox or EA account); folding them needs a checkpoint event of a new kind, a format decision that is not taken.

## Event log scale (A14, `session_events.rs`)

- **Indexes.** `event_log_target (target)`, `event_log_stamp (wall_ms, counter)` (the writer's newest
  stamp), `event_log_controls (kind) WHERE kind IN ('reverted','restored')` and
  `event_log_basis (basis) WHERE basis IS NOT NULL`. Created by `ensure_log_shape`, which both
  `ensure_schema` (fresh and unversioned files) and schema step 4 call.
- **Prefix reads are ranges.** `target >= prefix AND target < prefix_end(prefix)` (the last character
  plus one) so the target index is used; `substr(target, ...)` cannot use it.
- **`set_latest (key, wall_ms, counter, hlc_device, device, seq, value)`** holds the winning `Set` of
  each key, the same winner `sets::latest` picks from the whole log. `store()` maintains it for every
  newly inserted event: a `Set` is an upsert that wins only if its (hlc, id) is greater; if an undo
  event already points at it, or a `Reverted`/`Restored` of a set arrives, the key is recomputed from
  its own events (`newest_set`). `set_events` reads it through `present_prefix`. A file whose log has
  sets but whose `set_latest` is empty is filled by `backfill_log_shape` (step 4, or `ensure_schema` on
  an unversioned file). Rows are never written outside `store()`; tests that insert into `event_log`
  directly must not involve sets.
- **`event_log.basis`** is the derivation basis of a recorded session, so `console_events::reconcile`
  does not parse the log to learn which derivations already stand for a session. Reconcile loads only
  `console:` targets and the undo events.
- **Proof.** `session_events::scale_tests` runs each hot query over a 16 000-event log and asserts
  SQLite reports no full-scan steps and no sorts (`StatementStatus`), that the old `substr` query did
  scan (so the counter is meaningful), that the plans name the indexes, and that `set_latest` always
  equals `sets::latest` over `load_all` across reverts, restores and out-of-order imports.
- **Compaction is built** (`compaction.rs`, rules in `moth-core/src/events/README.md`). It runs at
  most daily after a sync pass, from a cutoff measured at `safe_now`: the clock capped by the newest
  event in the log and the oldest contact with any non-forgotten paired device. It is skipped (and
  tried again next pass) when a paired device was never heard from or the log holds an event of an
  unknown kind or a newer schema.
- **Snapshot chunks are built** (P10 slices 2-3): own old chunks are packed into pieces and the
  superseded files are deleted from the folder and from Drive; see "Own chunks packed into pieces".

## Reads do not write (A23)

- `repo::ensure_identity_rows` creates the profile and prefs rows at open; `load_profile` and
  `load_scalar_prefs` only read (a missing profile is an error, missing prefs are the defaults).
- `game_kinds::ensure` runs at open and after a PlayStation sync or connect, not inside
  `compute_games_in`; store syncs already call `reclassify`.
- `AppState::open_read` returns a connection with `query_only` on, and `library_commands::load_read`
  does the same for the library views. They are used by the `get_*` commands that only read: library
  view, shelves, game card, swap, log session, add game, add-copy candidates, fill hours, Year,
  public page, phone games, emulation, arrivals, pending placements, long sessions, remote play,
  coming back, Tonight, launch setup, cloud links, housekeeping, cover URLs, art report, automatic
  reports, repair banner, Rewind months and nudges, shell prefs. A test runs those builders on a
  `query_only` connection, so a write added to a read path fails the suite.
- Left on the read-write connection on purpose: `get_rewind_view` (saves the copy of a finished
  Rewind the first time it is opened), `get_first_run_view` (creates the draft), `get_settings_view`
  and `get_permission_view` (the notification permission check may record its answer).

## JSONL event log removed (A59)

The `events/<month>.jsonl` files were written on every watcher start and stop and every session, and
nothing read them. `watch::append_event`, `live::log_started` and `live::log_end` are removed,
`live::persist_ended` no longer takes the data folder, and the smoke test checks sessions only.


## One write discipline (`db::write`)

- **The rule.** Every write unit goes through `db::write(conn, |tx| ...)` (`db::write_msg` for `String` errors). Nothing outside `db.rs` calls `transaction`, `savepoint`, `Transaction::new_unchecked` or raw `BEGIN`/`COMMIT`/`SAVEPOINT`; the test `no_source_file_outside_db_rs_opens_a_transaction_of_its_own` scans non-test source and fails on them.
- **Why immediate.** In WAL mode a deferred transaction that reads and then writes after another connection committed fails at once with `database is locked`, and the busy timeout does not help. `BEGIN IMMEDIATE` takes the write lock first, so the read sees the latest data and the write cannot be refused for being stale.
- **Nesting.** At top level `write` runs `BEGIN IMMEDIATE` and `COMMIT`/`ROLLBACK`. When the connection is already inside a transaction it runs a `SAVEPOINT moth_write` (the name can repeat; savepoints are a stack) and `RELEASE`, or `ROLLBACK TO` plus `RELEASE` on error. So a helper that writes can be called alone or inside a bigger unit, and an inner failure that the caller handles undoes only the inner part. The closure gets `&Connection`, so functions that used to need `&mut Connection` for a `Transaction` take `&Connection`.
- **Load, change, save in one unit.** `library_commands::change`, `tonight::change`, `settings::change_prefs`, the prefs arm of undo and onboarding's `set_done`/`replay` load the prefs inside the write, so a set applied from another device between the load and the save is not reverted and re-broadcast. Writes followed by a record (settings toggles and values, inbox dismissals, long-session answers, fill-hours dismissals) are one write with the `set_events::sync_*` call.
- **`save_prefs`** loads the stored prefs inside its write and rewrites only the tables whose content differs from the new prefs; unchanged tables are not deleted and reinserted.
- **A21.** `session_events::record_based`, `amend` and `remove` emit the event and refresh the row in one write; a failure in either leaves neither.
- **One sync pass at a time.** `device_sync::begin` takes a turn on its database file (`BUSY_FILES`, process-wide; in-memory test databases are not locked, which also lets two in-process LAN peers with separate databases talk) next to the `PASSES` read lock that delete-all blocks. A second pass waits up to 5 s and is then skipped with "Another sync is still running, so this one was skipped." The wait is bounded because two LAN peers that connect to each other at once would otherwise wait on each other until the sockets time out. `begin` records local changes (`sync_lists`, `sync_settings`) in one write. Compaction runs inside that turn, after `PASSES` is read-locked, and takes `db::write` once per batch, never on the main or writer thread.
- **Emulator scans** hold the write lock during the directory walk (one write per scan).

### P5: sync correctness on today's formats

- **Identity links (A11).** `begin()` records game links before every pass (a path that writes `game_identity`
  without recording is caught up like lists and settings; `merge::record_identity` still records at once).
  `apply_remote` applies identity sets first: `moth_core::events::sets::plan_identity_apply` keeps links one
  hop deep, refuses self links and cycles (left as the table has them, retried next pass) and removes links
  the log does not hold, so the table follows the log and the next start emits no unlink for another
  device's merge.
- **Answers whose session is missing (A20).** `local_recorded` leaves an answer out of the comparison while
  its session is not here (`session_known`), so it is never recorded as removed; `apply_remote` writes it
  when the session arrives. No pending table: the log is the pending store.
- **Device-only toggles (A19).** `DEVICE_ONLY` holds `notif_permission`, `auto_reports` and `start_at_login`;
  the settings query leaves the last two out.
- **Switch (A12 stage 1).** `apply_days` records the Switch fact after the sessions, as `apply_psn` does.
- **`data-changed` (A26).** `device_sync::finish`, the common exit of folder, LAN and Drive passes, calls
  `data_changed::announce(after_pass(imported, applied))`: imported events mean Sessions, applied rows mean
  Library and Settings. `write_row` returns whether it wrote, so an unchanged row never counts. The shell
  bumps its revision and clears the view cache. Nothing is sent for a quiet pass.
- **Shared device id (A55).** After `begin`, folder and Drive passes call `guard_own_id`: chunks under the own
  device id are compared with the local log (`moth_core::events::shared_id`; the `own_verified@<sent key>:<fp>` install
  key remembers how far it looked, so only new chunks are read). A chunk past the local log or with other
  stamps means another install writes as this id, so this one mints a new id, restarts export positions and
  records a Sync problem. What this install wrote under the old id since the copy stays here; the other
  install's events with the same (device, seq) win on import. LAN is not checked (no shared storage).
- **Own chunk repair (sync rounds 14-17; redesigned in 17).** `check_and_repair_own` runs in the same place as the
  shared-id check and does two separate things.
  *Detection is read-only.* A chunk of the own id that reaches past the local log, or that opens under the current
  key with stamps the log does not have, means a copied install writes under this id. Chunks not compared before
  are opened once (the `own_verified` position moves past each whatever the outcome, so a chunk that cannot be read
  costs one try, not one per pass), and once a day a sweep opens every chunk of the own id, whoever wrote it,
  `RECHECK_BATCH` (20) per pass, so a large history costs a few chunks per pass for some days, not one burst
  (`shared_id::recheck`, time given as an argument). The sweep is what finds a copied install's late chunk, one inside
  a range this install already verified, and damage that comes later. All copies of a range are compared (Drive keeps
  one per code under the same name). No row records who wrote a chunk.
  *Repair is by coverage, not ownership.* A range is sealed again from the local log, under the same name, when all of
  these hold (`shared_id::mend_candidate`, `shared_id::covered`): its last event is at or below this code's export
  position (`sync_out:<fp>` or `sync_out_drive:<fp>`); at least one listed copy was read and failed to open (a read or
  download failure alone does not count, and a newer format never does); and no chunk that opens under the current key
  covers every event of the range. The reason it works: the current code's export covers 1..=position without holes,
  so a damaged chunk of the current code is a hole, and going back to an earlier code turns the ranges a later code
  overwrote into holes, which are sealed again. The cost of adopting a code is the earlier group's files that were
  overwritten on a folder (see the limits).
  Whether a copy opens under the current key is asked once per listed entry per pass (`Look::status`, memoized), so a
  big covering chunk is read once however many damaged ranges it spans; on Drive that is one download. The memo covers only the open decision: a memoized chunk whose events are needed is read again for them, so one chunk may be read twice in a pass. A read or
  download failure of an overlapping chunk means unknown, not missing: a range is skipped this pass only when the overlapping
  chunks that could not be read, together with the readable ones, would cover it (its own copies count as overlapping);
  an unreadable chunk that cannot close the gap does not hold the range back. A resealed Drive copy that fails to download does not
  cause another reseal. Widest first holds across the whole sweep: a narrow damaged range is skipped while a strictly
  wider damaged chunk that is itself a candidate overlaps it, since sealing the wider one covers it (on Drive the new
  copy is not in the listing yet). A wider range that never becomes mendable (a newer copy, or permanently unreadable) keeps the narrow damaged ranges inside it skipped. A range sealed in the pass counts as covering.
  *Holes by name.* The sweep also compares the listed chunk names with `1..=position`; a stretch no name touches (an
  own chunk deleted from the middle of the chain) is sealed from the local log in chunk-sized pieces
  (`shared_id::holes`, `seal_holes`). It runs in the pass that starts a sweep, on the listed names only (no chunk is read). On a fresh destination `seal_holes` writes the whole missing history in one pass, with no cancel check. A stretch whose events were all compacted away is sealed as an empty chunk named to its end, so a reader never mistakes it for "not written yet". An event too large for any chunk (`pending_events`) is left out with a warning; the chunk's named range absorbs its sequence number.
  *Pre-log stream.* The pre-log stream (stream `origin-<device id then>`, the device id the events were written under, with seq = the session row id; position key `sync_out_prelog`, and `sync_out_drive_prelog` on Drive)
  goes through the same repair (`repair_prelog`, Drive in `drive_pass`), so re-adopting a code reseals it too; the
  result never changes the device id. The own device folder must be a real directory (not a link) before it is listed,
  mended or written into (`stream_chunks`, `ensure_stream_dir`; export lists the own folder before `ensure_stream_dir` refuses). Folder: temp file, fsync, rename over the name (`write_chunk_file`). Drive: an upload of the same name; the
  damaged copy stays, a reader that is refused moves on to the next copy of the range, so a damaged sibling costs each
  reader one refusal. The local log is never changed. A seal that fails (disk full, offline) is retried by the sweep,
  not by every pass.
  *Honest limits.* Adopting a code exports the whole history under it, and on a folder that overwrites the same-name
  files an earlier code wrote (the chunk names carry no key), so the earlier group loses them until this install goes
  back to that code, when they are sealed again; the gap this leaves for K1 after K1 to K2 to K1 is sealed by K1's next
  daily sweep, so it can last up to 24 hours. On Drive both stay. A Drive listing that lags can make the hole check
  add one duplicate copy of a range; a wider seal that keeps failing delays the narrow ranges it spans until the sweep
  retries. Widest first can also overwrite an earlier code's file even when a narrower reseal would suffice. Chunks written before this change are mended too,
  there are no ownership rows to be missing.
  The position and sweep keys are per transport, named by the export position they follow:
  `own_verified@<sent key>:<fp>`, `own_recheck@<sent key>:<fp>` (position of the running sweep) and
  `own_recheck_at@<sent key>:<fp>` (when it began), with `<sent key>` = `sync_out` (folder) or `sync_out_drive`; the pre-log stream has its own markers, `@sync_out_prelog` and `@sync_out_drive_prelog`. Rows
  from before the transports had their own (`own_verified:<fp>`, `own_recheck:<fp>`, `own_recheck_at:<fp>`) are copied
  to both once and deleted (`seed_markers`), so an upgrade does not reopen the whole history. A new device id clears
  all of them.
  *Unreadable-file records (`close_if_none_left`).* A `chunk_unreadable` row counts as a failure that is left only
  while its `chunk_unreadable_last` is within `CONTINUOUS_GAP_SECS`; staler rows are dropped when a device recovers.
  A recovering device clears the other devices' report stamps only when it had a stamp itself, so a device that
  flaps without ever being reported no longer makes a still-failing one report again every pass.

### P7: skew-proof formats

- **Set values (A02).** `moth_core::events::skew::decode` reads a synced row's value with the columns this
  version knows: a plain value for one column, an array of exactly that width or an object holding every
  column for several. Fields of columns only a newer version has are kept in `set_extras` and written back
  with the row (as an object) when this device edits it; the writer records arrays otherwise
  (`WRITE_KEYED = false`, to be switched on one release after every reader accepts objects).
  `local_recorded` reads the log in the table's own form, so extras never read as a local change.
- **Unapplied rows.** A recorded value with another width, a key of another shape or a value the table
  refuses (a CHECK) goes to `set_unapplied` (value, what the table held, reason) and one Sync problem is
  recorded. `skew::hold_back` removes such keys from the comparison while the refused value is still the
  newest and the table is as it was, so no set undoes the other device's and no null is sent for a row the
  table lacks. A local edit of the row changes the table, is recorded and wins. `begin()` retries every
  unapplied row at the start of a pass (`retry_unapplied`), so an updated Moth applies them without new events.
- **Newer chunk format.** `take_chunk` answers `Taken::{Imported, Refused, Paused}`. A chunk in a format
  newer than `FORMAT` stops the import of that device only (`Report.paused`), records a Sync problem and
  adds a notice to the sync outcome; later chunks of other devices are read, and nothing is skipped
  forever because `have_up_to` has not moved.
- **Unknown event fields (A17).** `Event` keeps `extra` and `payload_extra`, so an event stored, exported and
  relayed by this version carries the fields a newer one added.
- **LAN (A18, A57).** See "LAN sync". The pure parts (hello, vector, offers) are `moth_core::events::lan`.
- Not done: one catalog for `LISTS`, `SETTINGS` and `WRITES`; settings values a newer version allows
  (`repo.rs`); a catalog kind for the paused and unapplied notices (the generated bindings are untouched).

### P11: emit first

- **Emit-first writes (A03 stage 2).** `set_events::put`, `put_many` and `put_identity` are the write path
  for synced rows: inside one `db::write` they compare the wanted value with what the log holds, emit a
  `Set` only for a changed key, then project that key into its table (`write_row` or `delete_row`).
  Device-only keys (`:notif_permission`, `:auto_reports`, `:start_at_login`) write the table only.
  `repo::save_prefs` turns the old and new `Prefs` into rows (`prefs_rows::rows_of`), takes `changes`, and
  sends removals first, so only the keys that differ are emitted and projected; rows it did not touch
  are never rewritten. A `prefs` row that does not exist yet is seeded unrecorded and recorded as a seed by
  the next open or pass (`emit_seed`, wall time 0), so it never beats a remote value.
- **Differences a reader may notice.** Set-like lists read back in the order rows were added; the stamp
  columns (`dismissed_at`, `decided_at`, `ignored_at`) are the projection time; a key holding U+001F is
  not stored (logged); a queue move is one change per moved row.
- **Undo of preferences (A63).** `set_events::revert_prefs` takes the before and after `Prefs`, leaves rows a
  later change replaced (the recorded value is no longer the undone one), emits `Reverted` for the events
  that made the others, and writes `before` for them, with a corrective `Set` where the log differs.
- **Console baselines (A12 stage 2).** `console_events::shared_psn` folds the shared console log into the
  baselines `apply_psn_in` diffs against, and `reconcile` writes the fold into `psn_minutes`, so a poll
  another device made moves this device's baseline. Open edges: a poll that arrives with an earlier stamp
  than one already applied re-splits the gains and can count twice, and a device on an older version does not
  share the baseline.
- **Still diff-captured.** `merge.rs`, `backup.rs` restore, `onboarding.rs`, `schema_v20.rs` and the
  `begin()` and open-time catch-up (`sync_lists`, `sync_identities`, `sync_settings`). They stay as the
  safety net until those writers emit first too.
- **Schema.** Unchanged (VERSION 4): the log already carries the same keys and values, and the upgrade test
  (`reopening_a_populated_database_keeps_every_projected_row_and_the_log_reproduces_them`) checks that
  reopening changes no projected row.

### P6: hardening without decisions
- **Steam key (A32).** `steam_api_key` is a secret-store name (in `KEPT_IN_KEYCHAIN` and the delete-all list). `steam_setup::migrate_legacy` runs at start: it stores the file key, reads it back, and only then removes it from `config.json`; a key already in the store wins, a corrupt config is left alone. `steam_key` falls back to the legacy field, so a locked keychain at start does not stop sync.
- **LAN listener (A33, A34).** `moth-core/src/events/lan.rs` holds the pure rules: `is_local_address` (loopback, private, link-local, unique-local; CGNAT, multicast and public are refused), `frame_limit` (64 KiB until the peer proves the key), `time_left` (an overall deadline for the hello, 10 s, and the connection, 300 s). The listener still binds `0.0.0.0` and drops other sources at accept (no interface enumeration); it runs a thread per connection, at most two, and logs one counted `connections refused` line per minute. `sync_lan_set` validates the peer list, saves the flag and list in one write, then starts or stops the listener (`apply_listening`). Every resolved address of a peer name is tried.
- **Randomness (A56).** Keys, nonces and OAuth secrets come from `getrandom`, not UUIDv4 bytes (which fix six bits). UUIDs remain for device ids and temp names.
- **Folder sync (A58).** `Moth` and `devices` must be real folders before anything is read or written (`shared_devices_dir`, `ensure_real_dir`). `read_capped` opens the file, then requires the opened handle and the path's own (non-following) metadata to be the same plain file, so a link or a swap after listing is refused.
- **Blocking work (A72, A15).** File dialogs run on `spawn_blocking`; `record_problem`, `note_screen` and `answer_crash_offer` are `command(async)`; `connect_store` is async with its network call on `spawn_blocking`. The experimental commands (`connect_experimental`, `sync_experimental`, `disconnect_experimental`) are async and run their body on `spawn_blocking`, since they take `running(c)` and do HTTP. The writer-task part of A15 is in "Background work (P12)".


## Clock policy (P8, `session_events.rs`, `device_sync/pass.rs`)

- **Hold, not clamp.** `import` compares each event's stamp with `now + HORIZON_MS` (5 minutes, `moth_core::events::horizon`). Events beyond it go to `event_held (device, seq, wall_ms, json, held_at)` instead of `event_log`, so they cannot win a conflict, move the writer's clock or show in any projection. Held events are remembered once; an event already stored or held is skipped.
- **Release.** `device_sync::begin` calls `release_held` at the start of every pass. `release_due` takes rows whose stamp is within the horizon, imports them normally, deletes the rows, then `set_events::apply_remote` and `console_events::reconcile` run and the UI is told.
- **No ping-pong, no gaps.** `have_up_to` and the LAN `held_by_device` vector count held rows, so a held chunk is not requested again. `pending_events` stops below the lowest held sequence of a device, so a relay never claims a range with a hole.
- **Writer.** `writer` resumes from the newest stamp not beyond now + horizon (`LAST_STAMP_SQL`), or from this device's own newer stamp (`OWN_AHEAD_SQL`, `INDEXED BY event_log_stamp`). A future event from another device therefore cannot run this device's clock away. Future events stored before schema 5 stay in `event_log` and are only ignored by the writer.
- **Notice.** `note_held` records a Sync problem of kind `clock_out_of_step` (words from `horizon::describe`: how many changes, from which device, how far ahead) and logs `clock skew held peer=.. sender=.. events=.. ahead_ms=..`; release logs `clock skew released`. The pass summary line ends with `held=N`. `auto_report` does not send this kind, because the fix is the person's.
- **Clock looked wrong (session label).** When `release_due` takes in a held `SessionRecorded` whose end (start when it has none) is more than `HORIZON_MS` past the `held_at` stored with it, `mark_clock` emits a `SessionAmended` with `clock_off` (`{device, minutes}`, source `clock`): the device's name from `sync_peers::peer_names` (its id when unnamed) and the lead in minutes. It is an event, so every device shows the same mark. The table keeps the raw state (`sessions.clock_off` JSON, `clock_kept`) so `verify` stays exact; `SessionRow.clock_off` is the view and is `None` once the times were kept or edited. "Keep these times" is `session_events::keep_clock` (`YearSessionEdit::KeepTimes { id }`): a sticky `clock_kept` amendment, so a later mark, from any arrival order, cannot bring the question back; undo re-records the session as the row stands and, when the row still carried an open mark, emits the `clock_off` amendment again (`record_based`), so undoing Keep, an edit or a delete brings the warning back (a backup restore keeps `clock_off` too). `mark_clock` skips a session already kept or edited. Moving a session to another game (`move_session_by_id`) does not set `edited` while a mark is open, since `edited` hides the mark and a move says nothing about the times. Only a clock running ahead by more than the horizon at receipt can be told, and only for sessions that were held; sessions that arrived before this was recorded cannot be labelled. A receiver whose own clock is wrong may mark honest peers, and Keep dismisses that.
- **Recovered after a crash.** `live::EndReason::Recovered` is what `end_if_gone_after_restart` ends a session with; `live::insert_pending` passes it as `TrackedSession.recovered`, stored on `SessionRecorded.recovered` and `sessions.recovered`, so it syncs with the session. Sessions recovered before this build carry no flag. A backup does not carry the flag (`BackupSession` has no field for it).
- **Limits.** A device whose own clock is far ahead keeps monotone stamps. A device whose clock is far behind holds everyone else's recent events until it catches up; the notice is neutral about whose clock is wrong.

## Background work (P12: A22, A09, A15, A48)

The rules (who may start, when work counts as settled, the log lines, the wording shown to the person) are pure and live in `moth_core::background`. `tasks.rs` is the registry that applies them; `writer.rs` is the queue that change commands run on.

### The registry (`tasks.rs`, A22)

- **Everything is named.** `Tasks::spawn_loop(name, first, every, body)` runs a loop on a thread named `moth-<name>`; `spawn_job(name, body)` runs a one-shot job; `enter(name)` marks a piece of work that runs on someone else's thread (a LAN connection, the library sync, a writer job). All of them count as in flight until the returned `Work` is dropped.
- **Waits are interruptible.** A loop sleeps on a condition variable and looks at least every 250 ms, so a loop with a six-hour interval still ends at once. Nothing sleeps with `thread::sleep` any more in the loops below.
- **Cancel between steps.** `Work::cancelled()` and `Gate::check()` (library sync) say "wind down" when a pause, a delete or the exit is under way. A pass keeps what it already wrote; it never leaves a half state because every change inside a pass is its own `db::write`.
- **Refusals are logged.** A pass that is not admitted logs `loop pass skipped loop=<name> reason=paused|wiping|stopping`. A loop logs `loop started`, `loop pass end ms=`, `loop pass panicked`, `loop stopped passes= skipped=`; a panicking pass is caught and the loop goes on. The quiet-down logs `quiesce scope=<passes|everything|shutdown> waited_ms= stuck=`.
- **Registered loops and jobs.** Loops: `routines` (daily backup, automatic store sync, unofficial connectors), `device_sync` (folder), `drive_sync`, `lan_peers`, `installed_schedule`, `phone_usage`, `phone_timer` (Android). Jobs: `installed_scan`, `cover_fill`, `emulator_covers`, `phone_resume`, `count_resume` (Android only, the anonymous count when the app comes to the front). Entered work: `lan_serve` (each connection), `library_sync`, every writer job. Services: the watcher (paused and stopped through `WatchHandle`), the LAN listener (stopped at the exit), the writer (its queue closed at the exit).
- **Not registered, on purpose.** The launcher's child-wait thread (`moth-launched`) lasts as long as the game, so waiting for it would hang a delete for hours; its only write, `discard_live`, goes through `db::open`, which refuses a wiped file. `moth-launch-ok`, `moth-log-trim`, the store-login window timers and the auto-report thread only touch files or windows and end on their own; the auto-report thread has no app handle (it also runs from the panic hook).

### Quiet-down (A09)

- `pause(Scope::Passes, limit)` parks the loops and refuses new work, then waits for what is in flight. Restore (`import_file` with `ImportKind::MothJson`) uses it, and the import itself now runs on `spawn_blocking` instead of the runtime thread. Library sync, folder/Drive/LAN passes and writer jobs wait or are refused (`Moth is restoring a backup...`).
- `pause(Scope::Everything, limit)` also pauses the services. Delete-all uses it: it sets the wipe flag, waits up to 30 s, and if work is still running it clears the flag and answers `Moth is still finishing <names>, so the delete was not started and nothing was changed.` Nothing has been backed up or removed at that point. After a successful delete the pause is kept (`Pause::keep`) so nothing restarts beside the wipe; a failed safety backup drops it and the loops and the watcher resume.
- `Tasks::shutdown(limit)` runs at the exit: no new work, loops end, passes see `cancelled()`, the LAN listener and the watcher stop, and the writer thread ends. Names that did not end in 3 s are logged (`exit left background work running`).
- Deadlock rule: a registered body that asks for a pause gets an error after its limit, never a hang; the state mutex is never held while work runs; delete-all pauses the background work first and only then takes `device_sync::block_passes()`, so a pass visiting several peers sees the cancel between peers (`Work::cancelled`) and releases its read guard instead of stalling the write lock; passes hold a read guard only while they run.

### The writer (`writer.rs`, A15)

- **One FIFO thread.** 73 data-changing commands are now `async` wrappers: `#[tauri::command] async fn name(app, ...ipc args) { writer::run(&app, "name", move |app| name_now(...)).await }`. The old body is `name_now`, unchanged, and still takes `State<...>` and `AppHandle`. The window never waits on SQLite or on a lock held by a pass: the main thread only enqueues.
- **Refusals.** `run` refuses at once while the wipe flag is set, and a job that reaches the front during a wipe, a restore or the exit answers with why instead of running. That closes the gap where a command queued just before a delete-all wrote into the new empty file.
- **Asleep while idle.** The thread blocks on its queue and wakes only for a job. At the exit the `writer` service closes the queue: the jobs already queued answer (refused, Moth is closing) and the thread ends. Until performance pass nine it woke every 250 ms to look for the exit, four wakeups a second all day.
- **Observability.** A job slower than 1 s logs `writer job was slow name= ms=`; a queue deeper than 8 logs `writer queue is deep`; a panicking job answers `Something went wrong saving this. Nothing was changed.` and the queue goes on.
- **Stay on the main thread** (`ON_THE_MAIN_THREAD` in the writer test; any other plain `#[tauri::command] fn` fails the test): `restart_app` (tears down the tray and windows before the restart), `clear_game_location` (one in-memory store), `keep_undo_tokens` (replaces the undo store's short kept-token list under its own mutex, no database) and `cancel_sync` (must not wait behind a long job). `open_install_folder`, `show_in_store`, `uninstall_game`, `play_cloud` and `play_remote` are `#[tauri::command(async)]` (they read the catalogue language or spawn a process), and so, since performance pass six, are the commands that open a page outside Moth: `open_support_link`, `open_umu_page`, `open_protondb`, `open_connector_page` and `start_nintendo_login` (the last two open the database to check the connector is on; all five spawn the browser, and the `open` crate initialises COM itself on Windows).
- **Ordering.** Two commands sent one after the other from the webview keep their order only if the second is sent after the first's answer or reaches the queue after it; the async command is polled on the runtime, so the enqueue point is not strictly the arrival order (decision: accepted, the frontend awaits each change before sending the next dependent one).
- **Not done.** The World cached per database generation (the second half of the A15 Fix) is deferred: it needs a change counter every writer bumps, which is its own step.

### Locks and statics (A48)

Rule: a lock in this table is taken for a short in-memory change unless the Held column says otherwise; no lock is taken while a lock of a later row in the same group is held; `db::write` itself takes none of them; a lock that is held across database waits (up to the 10 s busy timeout) is named in the Held column and must never be taken from the main thread or from inside `INIT_LOCK`.

| Static | Where | Held | Why |
|---|---|---|---|
| `INIT_LOCK` | `db.rs` | database | first open of a file runs schema setup once |
| `SEEN` | `peer_live.rs` | memory | the game each paired device last told, with when it was heard |
| `TOLD` | `live.rs` | memory | the game line last told to paired devices, so only a change runs the quick pass |
| `READY` | `db.rs` | memory | files already set up |
| `FLOW` | `github_star.rs` | memory | the one GitHub star device flow: its run number and state, read by `star_status`, replaced by `star_start`/`star_cancel` |
| `WIPED` | `db.rs` | memory | files refused after a delete |
| `NEWER` | `db.rs` | memory | files from a newer build, opened read-only |
| `READ_POOL` | `db.rs` | memory | small bounded pool of idle `query_only = ON` SQLite read connections, keyed by path and file identity; invalidated on init/wipe/exit and never held across database calls or another lock |
| `PASSES` | `device_sync/pass.rs` | database | read guard for the length of a pass; delete-all writes |
| `BUSY_FILES` | `device_sync/pass.rs` | memory | one pass per file; waiters poll, 5 s limit |
| `KEY_LOCK` | `device_sync/key.rs` | file | the sync key file |
| `REMOTE_OFF` | `updates.rs` | memory | connector ids the update manifest turned off |
| `DEVICE_LOCALE` | `repo/settings.rs` | memory | the webview's locale as the page reported it; read once to pick the prices country, never held across a call |
| `UNSENT` | `report_gather.rs` | memory | the bundle the last failed `send_report` held, for 30 minutes, so "Save to file" writes that same bundle |
| `TOKENS` | `igdb.rs` | memory | Twitch tokens for IGDB, by Client ID and token address, until they expire; cleared when the key is saved or removed. Reached through `IgdbEndpoints::production()`; tests use their own `TokenCache` |
| `RELAY_WAIT` | `igdb.rs` | memory | Until when Moth's lengths relay asked Moth to wait (its 429's `Retry-After`). Reached through `IgdbEndpoints::production()`; tests use their own `RelayWait` |
| `DEVICE_LANGUAGE` | `repo/settings.rs` | memory | the device's language, set at startup by `set_device_locale`; read only to resolve the `auto` language setting |
| `READER` | `ipc.rs` | memory | the language the page was loaded in, set by `ui_copy`; read when an `IpcError` is serialized to put an English catalogue key in that language |
| `STATE_LOCK` | `updates.rs` | file | every load-change-save of `update_state.json` (`updates::edit`); only file I/O is done while it is held, never a database call or another lock |
| `SERIAL` | `updates.rs` (tests) | none | test-only; keeps the tests that touch `REMOTE_OFF` from running at once |
| `LAST_PASSES` | `device_sync/pass.rs` | memory | last pass per transport for the self-check; held for a map insert or read |
| `LAST` | `check_device.rs` | memory | last self-check result; held for a clone or replace |
| `LOCK` | `live.rs` | database | read-modify-write of the live state |
| `SAVE_LOCK` | `live.rs` | database | one session save at a time |
| `SAVED_DEVICES` | `live.rs` | memory | last saved device names |
| `ROUND` | `phone_games.rs` | database | one usage round at a time |
| `WRITING` | `phone_glance.rs` | database read, file | one widget snapshot at a time (G2); a nudge waits and writes again with the newer data |
| `ALL` | `unofficial_connectors/locks.rs` | network | read by every connector call (`running(c)`); delete-all takes it for writing after the pause, so it waits for every call in flight |
| `ONE` | `unofficial_connectors/locks.rs` | network | one mutex per connector, taken after `ALL`: one call per connector at a time, unrelated connectors in parallel |
| `RUNNING` | `licence_upkeep.rs` | network, file, database | one theme-pack download or membership renewal pass at a time |
| `RUNNING` | `save_backups.rs` | memory | appids with a save backup under way; held for a set insert, remove or lookup |
| `GOG_REFRESH` | `fetch/auth.rs` | network, keychain write | one GOG token refresh at a time, from reading the saved sign-in to saving the new one; taken before `STORE_LOGINS` |
| `EPIC_REFRESH` | `fetch/auth.rs` | network, keychain write | one Epic token refresh at a time (the refresh token rotates); same span and order as `GOG_REFRESH` |
| `STORE_LOGINS` | `disconnect.rs` | database, keychain | one store sign-in, refresh save or disconnect at a time; held across the check and the write |
| `GENERATIONS` | `disconnect.rs` | memory | per data folder and store, how often a GOG or Epic login was replaced or removed; held for a map read or increment, under `STORE_LOGINS` for the increment |
| `ACTIVE` | `unofficial_connectors/locks.rs` | memory | claims per connector and folder |
| `ACTIVE_LOCK` | `covers.rs` | memory | the cover fill's active state: a request, a fill starting and an ending's check-and-clear never interleave (held for a few atomic reads and writes, nothing else is taken under it) |
| `LISTENER` | `lan_sync/listener.rs` | thread join | the accept thread (blocking `accept`), woken and joined on stop, at most about 1.5 s |
| `LAST_FIND` | `lan_sync/pass.rs` | memory | when the moved-device search last ran (at most once a minute); held for the read and the write of one timestamp |
| `ANNOUNCED` | `lan_sync/listener.rs` | memory | the running announcement and its multicast hold; held to replace or drop them |
| `LAST_FOCUS` | `lan_sync/background.rs` | memory | when the window-focus pass last ran (at most every twenty seconds); held for the read and the write of one timestamp |
| `STOPPING` | `lan_sync/listener.rs` | thread join, bind retries | an accept thread whose stop timed out; taken under `LISTENER` when listening is turned back on, woken again and the port bound again for at most about 3.5 s |
| `STARTED` | `launcher.rs` | memory | started games |
| `STARTING` | `launcher.rs` | memory | launches under way |
| `PARSED` | `json_io.rs` | memory | parsed JSON cache |
| `DERIVED` | `json_io.rs` | memory | derived values cache |
| `WORLD_CACHE` | `library.rs` | memory | the last `World` and the read-only connection that watches its database; `World::load` runs outside it |
| `PATH_LOCKS` | `json_io.rs` | file | one writer per JSON file |
| `ONE_AT_A_TIME` | `secrets.rs` | file | keychain access |
| `KEYCHAIN_NOTES` | `secrets.rs` | memory | locked-keychain wait and refused-write names |
| `READS` | `secrets.rs` | memory | recent keychain answers, taken inside `ONE_AT_A_TIME` |
| `FLOWS` | `steam_qr.rs` | memory | the QR sign-in in flight (client id, request id, challenge) |
| `CACHE` | `steam_qr.rs` | memory | the last Steam access token, per data folder |
| `REVOKE_ASKED` | `steam_qr.rs` | memory | tests only: refresh tokens a revoke was asked for |
| `LOGS` | `problems.rs` | memory | log folder (set once) |
| `WRITE` | `problems.rs` | file | the problems file |
| `PENDING` | `problems.rs` | memory | crash note |
| `AUTO_CRASH` | `problems.rs` | memory | crash note for the report |
| `DETECTION` | `problems.rs` | memory | detection summary |
| `TRIED` | `auto_report.rs` | memory | reports tried |
| `FILE_LOCK` | `auto_report.rs` | file | the report state file |
| `BUDGET_LOCK` | `times_up.rs` | file | tonight's budget file |
| `PLAN_REMINDER_LOCK` | `routines.rs` | database | serialises checking and recording today's play reminder between the watcher and routines threads |
| `FRESH_REMINDERS` | `routines.rs` | memory | short-lived grace map holding off a reminder just toggled on today; never held across database calls |
| `HEALTH` | `watch_health.rs` | memory | watcher health |
| `FLAGGED` | `needs_repair.rs` | memory | databases flagged for repair |
| `FAILING_STEP` | `report_state.rs` | memory | the failing sync step |
| `SHARED` | `idle.rs` | memory | the idle watcher |
| `PADS` | `idle.rs` | memory | the Windows game pad packet numbers, held only to read and update them |
| `SKIPPED` | `installed_scan.rs` | memory | folders skipped |
| `LAST` | `desktop.rs` | memory | window geometry |
| `MISSES` | `proton_run.rs` | memory | lookup misses |
| `DEVICE` | `diag.rs` | memory | device name in log lines |
| `SAVED` | `diag.rs` | memory | developer-log preferences |
| `FILE` | `diag.rs` | test only | a test log file |
| `TEST_LOCK` | `diag.rs` | test only | serialises tests that read the log |
| `SESSION` | `pairing_app.rs` | memory | the open pairing dialog's session (held only to clone or swap the handle) |
| `FOLDER_PAIRING` | `device_sync/folder_pair.rs` | memory | the open folder pairing (held for one command: a look at the shared folder's `Moth/moth-pair` files and the key read or adoption it leads to) |
| `MULTICAST_HOLDS` | `pairing_app.rs` | memory | how many pairing screens and nearby glances hold the Android multicast lock (held only to change the count and call the bridge) |
| `NOT_ON_PEER` | `cover_sync.rs` | memory | keys a PC said it has no art for, remembered six hours so the phone does not ask again (held only to read or change the map) |

A test (`tasks::tests::every_lock_in_the_source_is_in_the_lock_table`) fails when a `static` holding a `Mutex`, `RwLock` or `LazyLock` is added without a row here. Moving these statics into managed state (so they can be reset per test and per data folder) is deferred: none is a known bug, and the table is what lets a reviewer see a new lock.

## IPC hygiene (P13: A24, A25, A70, A71)

### IPC errors (A24)

Every `#[tauri::command]` answers `IpcResult<T>` (`ipc.rs`), a `Result<T, IpcError>`. `IpcError` is `{ code, message }` on the wire (`ErrorCode`: `not_found`, `busy`, `wiping`, `locked`, `invalid`, `network`, `internal`). The command bodies (`*_now`, helpers) still return `Result<T, String>`; `?` converts at the command boundary through `From<String>`, which calls the pure `moth_core::ipc_error::classify`:

- A sentence written for people (it names no file, type, SQL, OS error or Rust path) passes through unchanged. Its code comes from phrase lists (invalid, not found, network), `Internal` when none match.
- The wipe, still-finishing and busy refusals (`Refusal::message`) keep their wording and get `wiping` or `busy`. A locked database or secret store and a full disk use the error catalog's sentence.
- Technical text (`is_technical`) is replaced by one generic sentence (or, for a network failure, "couldn't reach the service"). The raw text becomes `IpcError.detail`, which is `#[serde(skip)]` and never leaves Rust; `From` writes it to the developer log (`command failed code= detail=`) with URL queries stripped.

**Other languages: classify on English, translate after.** `classify` reads English phrases, so translated text never goes to it (a German network error would lose its `network` code). `ipc_error::classify_in(lang, english)` (and `IpcError::localized`) classifies the English text, then translates only the message, which covers `COULDNT_REACH` and `SOMETHING_WENT_WRONG`. The catalogue sentences (database locked, secret store locked, disk full) are built from several keys, so `classify_in` builds them again with `CatalogKind::entry_in(lang).sentence()` instead of looking the joined English up. Sentences with a name slot get their code where they are made: `ipc_error::unreachable(lang, name)` (`UNREACHABLE`, "Couldn't reach {}. Make sure you're online, then try again.", code `network`) and `key_refused(lang, service)` (`KEY_REFUSED`, code `invalid`). Code that returns English `String`s keeps the English sentence (`ipc_error::english(template, name)`) and the command maps it with `classify_named(lang, text, &[names])` (the IsThereAnyDeal and SteamGridDB key commands, `steam_public_fetch::for_reader`). `cover_view::error_text` returns a `Classified`, so `picture_gone` keeps its code with a translated sentence. `INTERRUPTED` ("Moth couldn't finish this. Try again.") is what a command says when its worker thread didn't answer. A writer command whose closure returns fixed English sentences (keys) maps its result with `IpcError::translated(lang)`: `From<String>` has already classified the English, and only the message is then put in the reader's language (`choose_avatar`, `clear_avatar`, `add_cloud_link`, `start_fresh`). Plain `?` on a `String` without it still goes through `From<String>` with English; the unofficial connectors' "Couldn't reach {company}" is translated where it is built and so reaches `classify` as translated text (code `internal` outside English; only `picture_gone` is read by the page).

Defaults chosen without Nenad: an unclassified authored message keeps code `internal`; the generic wording is "Something went wrong. Try again, and if it keeps happening, send a problem report."; detail is logged at `info`.

The page: `tauri.ts` `call()` turns a rejection shaped like `IpcError` into a `MothError` (`app/src/api/errors.ts`, an `Error` with `.code`). `messageOf(e)` is the one place that turns any rejection into the sentence shown; the per-file `e instanceof Error ? e.message : String(e)` copies are gone.


Errors in the reader's language (2026-12-05): an error is classified on its English text and translated after.
`IpcError` serializes its message through `tr` in the language the page was loaded in (`ipc::set_reader_language`,
set by `settings::ui_copy`, which the page calls at every start and after the language changes), so any message
that is still an English catalogue key when it leaves reads translated; a sentence already worded (with names or
numbers filled in) passes unchanged. English messages that are meant as keys are marked with `i18n_key` so
`scripts/rust_keys.mjs` finds them. Busy refusals (`background::Refusal`, `still_busy_message`) stay English
constants for `ipc_error::classify`; which work is still running goes to the log. A problem's title is
translated when its stored message is a catalogue key; other stored messages show as they were.
### The generated contract (A25)

`command_names.rs` has two tests. The first compares the `generate_handler!` list in `lib.rs` with the command names `tauri.ts` calls. The second (`contract`) parses each registered command's source with `syn` (dev-dependency) and writes `app/src/bindings/commands.ts`:

- `Commands`: for every command, `{ args, result }`. Arguments are camelCased as Tauri does; `State`, `AppHandle` and window parameters are skipped; `Option<T>` is an optional `T | null`; `IpcResult<T>` is `T`.
- `Events` and `EVENT`: every event name and payload type, read from `events.rs`, where each name is one `pub const` and its payload is the `/// payload: Type` line above it. Emit sites use those constants, so a name exists once in Rust.

`tauri.ts` calls `call(name, args)` and `on(EVENT.X, handler)`, so a wrong command name, argument or result is a compile error. `CI` already fails on drift in `app/src/bindings`, which now covers the contract. Types named in a command signature must have the same name as their ts-rs binding (`ProfileCheck` is imported as `FirstRunProfileCheck` for that reason).

The six uncalled commands the register listed were removed in P2, and the name test keeps the Rust list and the adapter equal. The copies in `MothApi.ts`, `unavailable.ts` and the fixtures stay: each is typed against `MothApi` (a missing or wrong method fails `tsc`) and carries its own behaviour (the unavailable adapter is spread in about twenty tests, which rules out a generated proxy). `tauri.test.ts` keeps its row-per-method table, the runtime check of exactly what each method sends. `writer.rs`'s main-thread allow-list is unchanged (14 entries).

### Closed sets (A70)

`sync_store` takes `SyncScope`, `disconnect_store` takes `DisconnectStore`, `play_cloud` and `remove_cloud_link` take `Service`, `get_permission_view` takes `AskKind`. They are serde enums exported through ts-rs, so an unknown value fails at deserialisation and the hand parsers (`parse_scope`, the string `match` in `disconnect`, `reason`) are gone. The page turns a Settings row id into the enum with `asSyncScope` / `asDisconnectStore` (`app/src/api/closedSets.ts`).

Not converted: `set_setting(key)`. The 37 keys come from the settings tables (`SETTINGS_TOGGLES`, `SETTINGS_VALUES`, two prefs keys) and the view rows carry them as strings built in `moth-core`; a hand-listed enum would duplicate the tables. `apply` rejects an unknown key with an `invalid` error. The same goes for the store ids in the login commands (`get_store_login_url`, `connect_store` and friends, GOG and Epic only), which still validate by hand.

### Command manifest and confirmations (A71)

In-page confirmations stay (Nenad's decision, `review/log.md`): no native confirmation dialogs. The page remains the trust boundary for "asks once" and `confirmed`; the strict CSP is the protection.

An `AppManifest` in `build.rs` was not added. With a manifest every command needs an `allow-` permission in a capability file, and a command missing there is refused at run time, on desktop and Android alike. Nothing here can run the app to prove that all 200-odd commands, the store login window and the Android build still reach their commands, and a unit test cannot see a capability refusal. It is the one item left for a person to try with a running build; the generated `Commands` list is the source to build the manifest from.

## Layering (P14: A36, A37, A42, A38)

- **Moved to `moth-core`** (old `crate::` paths are `pub use` re-exports): `prefs`, `library_ops`, `prefs_merge`
  (backup's `sanitise_prefs` and `merge_prefs` with the `Tally` of what changed), `game_rows` (the `GameCard`
  read model and `build_cards`, the shaping that followed `views.rs::compute_games_in`'s loading) and `world`
  (`WorldData`, `WorldSession`, `build_games` and the Library, card, swap, log, add-game and store-mismatch
  builders).
- **What stayed.** `library.rs` holds `World`, which wraps `WorldData` (`Deref`) and loads it from SQLite;
  `world_session` turns the clock and the stored time zone into the local day, hour and minute core needs.
  `views.rs::compute_games_in` only loads rows. Tests that need a database stay here; the rest moved with the code.
- **Not moved.** The `watch.rs` process matchers (entangled with `sysinfo`; A39 reworks the quadratic matching).
  The undo prefs merge was already event-based, so there was nothing to move.
- **Week choices.** `moth_core::week_picks` makes the Finish by chips, the week list and the "Earlier" weeks from
  `prefs.week_start`; the card's plan section and the log view carry them, so the page no longer does week maths.
- **Text rules shared with the page.** The Library filter and the fill-hours box run on every keystroke, so they
  stay in TypeScript; `moth-core/testdata/text_parity.json` holds cases that `search::matches_haystack`,
  `fill_hours::typed_hours` and their TS twins must all answer the same.
- **A38 stays open.** The persistence and platform seam is built when a non-Tauri platform is scheduled; the moves
  above are the part that made it cheaper.

## Module splits (P15)

- **Pure moves, old paths kept.** `watch`, `repo`, `launcher` and `commands` became folders whose `mod.rs` does
  `pub use <module>::*;` for each child, so every `crate::repo::x`, `crate::watch::x` and `crate::launcher::x` path
  is unchanged. Items shared between siblings are `pub(super)`; tests live next to the code they test, and shared
  test helpers are in the folder's `test_support`. `command_names.rs` finds a command in any file of its module.
- **Process matching (A39).** `moth_core::process_match` takes plain data. `ProcessList::new` lowercases each command
  line once per poll (and a slash-normalised copy); `match_running` indexes executable names by first character,
  prefilters on word boundaries and then verifies with `names_program`, the old exact test. The old scan is kept in
  the module's tests and compared with the new one on a fixture set. Two results that used to depend on hash-map
  order are now fixed: a process that several registered names match belongs to the lowest appid, and the debug
  display shows the lowest-pid command line.
- **Merge rules (A62).** `merge.rs::RULES` lists every table with an `appid` column and what a merge does with it
  (`Move`, `Combine`, `Drop`, `Skip`); a test fails for a table without a rule.
- **Skipped.** A64 (sidecar state to tables) and A69 (Cargo workspace): see their Status lines in
  `review/ARCHITECTURE_REGISTER.md`.

## Settings stay on the device (A19, P17b)

`moth_core::device_settings` lists the ten switches that sync (`SYNCED_TOGGLES`), the other switches (`DEVICE_TOGGLES`) and the values (`DEVICE_VALUES`) that never leave the device. `set_events/` records and applies only the synced switches and no settings values; `recorded_prefs` and `put_in` skip device-only keys, so old events for them are ignored, not deleted. A test compares the SQL lists with the Rust lists. A new setting is device-only unless it describes the person's library, plan, devices they play on, or what they share.

## Experimental connectors off switch (A68, P17b)

GOG, Epic, PlayStation, Nintendo and Xbox's Microsoft route (`xboxlive`, G5) each have a device-local switch `connector_off_<store>` (default off, never synced; `repo::connector_off`). Off means `fetch_store_library`, `sync::open_run`, the Epic art step, the self-check's live calls, `connect_store`, `store_login_start`, the PlayStation and Nintendo sign-ins and the background sync make no call. Rows say "Turned off"; tokens, games and hours stay; Disconnect still works; a turned-off GOG or Epic does not count as connected. The command is `set_connector_off`. Stance: CONNECTORS_SPEC.md.

Connector review round (C1-C10): the check covers every store, including Steam, Itch and Xbox, in `fetch_store_library`, `update_key_store`, `set_store_key`, `sync::open_run` and the Steam sign-in window (checked on `PageLoadEvent::Started` too). GOG/Epic token refresh is one function (`fetch::refresh_token`): only HTTP 400/401 mean the login expired (`Ok(None)`); transport errors, 5xx and 429 are errors and the stored login stays. `disconnect::guard()` is a global lock taken by Disconnect, by the refresh save and by `update_library`, so a running sync cannot put a token or games back after a Disconnect (`drop_disconnected`). The public Steam list carries a `complete` flag and goes through `key_library_apply`; a game without `hoursOnRecord` is "unknown" (not 0 minutes). `steam_public_fetch` treats only a redirect to `/login` as private and follows one same-host redirect. `steam_profile` is in the `delete_all` allow-list. `onboarding::build_first_run_view` loads the world, connections and sync state once.

## Updates (`updates.rs`, `moth_core::update`, A46, P17b)

- **Public repository name (2026-11-25).** Every string that names the repository comes from `moth_core::public_repo!()` (`"GetMoth/Moth"`, a literal so `concat!` can build constants from it) or `moth_core::PUBLIC_REPO`: the About links (`settings_view::about::REPO_URL`), the GitHub-release fallback manifest (`update::MANIFEST_FALLBACK_URL`), the "Report a bug" / "Request a feature" issue links (`problem_report::ISSUES_REPO`) and the HTTP `User-Agent` (`fetch::USER_AGENT`). No code string names a personal handle; `public_repo_tests` holds that. `worker/wrangler.jsonc` `GITHUB_REPO` (where the report worker files issues) is deploy configuration and changes with the worker's next deploy, not here.
- **Manifest.** `https://updates.getmoth.app/v1/manifest.json`: `version`, `notes`, and `assets` (kind, https url, sha256, size), optional `disabled_connectors` and `min_sync_version` (see "Sync compatibility" below). A signed manifest always delivers its switches. `moth_core::update::parse_manifest` refuses only a list over 64 KiB, one that is no JSON object, one whose `version` is no version, and one whose `notes` are missing, not an object, or name another version. Everything else degrades (round 6, 2026-12-04): an installer entry this build cannot read (a kind it does not know, such as a later `flatpak`, a field of the wrong type, an entry that is no object) or that breaks the rules (not https, no sha256, size 0 or over the cap) is dropped and the others stay (`sound_assets`); a kind that more than one entry names (counted before anything is dropped, a kind this build does not know aside) offers no installer, so dropping one entry can never hand its kind to a sibling built for another device (round 7); `assets` missing or not a list is no installer, so no Update is offered; `disabled_connectors` missing, null or not a list is none, and ids that are not 1 to 24 of `a-z`, `0-9`, `_`, repeats, and those past the first 16 are dropped (`sound_connectors`); a `min_sync_version` that is not a whole number up to u32 is none. The notes are not held to the release-notes rules: a bad date becomes empty, the summary and changes are cut to one line of 140 and 200 characters, only the first 12 changes stay, sections that break the rules are dropped, and notes left with no change read as none (`lenient_notes`), so a later release that loosens any rule still reaches older apps with its update and its switches. Notes left with no summary, change or section are no notes in `view` (`has_notes`): the row says "This version has no release notes." instead of "Read what changed, then update.", the inbox item has no second line, Update installs without the What's new dialog, and Settings' What's new still shows this build's own notes (round 8).
- **Signed manifest.** The manifest is trusted only with a detached Ed25519 signature next to it: `manifest.json.sig` (and `update-manifest.json.sig` beside the GitHub release copy), one line of base64url without padding (86 characters) over the bytes `moth-update-manifest-1\n` followed by the manifest file's exact bytes. Chosen over a signed envelope because the manifest stays a plain JSON file anyone can read, both hosts serve static files, and the app verifies the bytes it downloaded before parsing them (`moth_core::update::read_signed_manifest`), so there is no canonical-JSON question. The context line keeps a manifest signature from meaning anything else. `fetch_manifest_from` reads the manifest, then `<url>.sig` (1 KiB cap); a missing `.sig` (any non-200), a malformed one, a signature by another key or of other bytes, a weak key, or no key at all are all one refusal: "The update list isn't signed by Moth, so Moth ignored it." / "This copy of Moth has no update key, so it doesn't trust any update." (no address, like the other failures). A refused primary counts as failed, so the fallback is tried under the same rule. Only a verified manifest sets the update notice, `disabled_connectors` and `min_sync_version`. The sha256 check of the download stays: the signed manifest is what makes that hash trustworthy. The update key is separate from the licence key and verification uses `verify_strict`.
- **The update key (made 2026-11-26).** `moth_core::update::UPDATE_PUBLIC_KEY` is the real public key (seed at `~/.config/moth/update_seed.hex`, never in the repo). A build made before the key was committed holds the placeholder, which parses as no key, so it refuses before any request and never offers an update. The key ceremony, done once by Nenad on his own machine:
  1. `node scripts/sign_update_manifest.mjs keygen --out ~/moth-keys/update.seed` (a path outside the repository; the tool refuses one inside it and never overwrites). It writes the 32-byte seed as hex with mode 600 and prints only the public key line. Back the seed file up offline; losing it means a new key and a release that carries it before any update signed with it can be trusted.
  2. Paste the printed line over `UPDATE_PUBLIC_KEY` in `moth-core/src/update.rs`, run the moth-core tests (`the_compiled_key_is_the_placeholder_or_a_sound_key...` checks it is a real, non-weak point) and commit. Only builds made after this commit accept updates.
  3. For each release: `node scripts/sign_update_manifest.mjs sign manifest.json --seed-file ~/moth-keys/update.seed` (or `MOTH_UPDATE_SEED_FILE`, or `MOTH_UPDATE_SEED` holding the hex for a CI secret) writes `manifest.json.sig`; it refuses a seed whose public key is not the compiled one. Upload both files to `updates.getmoth.app/v1/` and attach `update-manifest.json` with its `.sig` to the GitHub release. `verify manifest.json` checks the pair against the compiled key. Edit the manifest only before signing: any byte changed afterwards (even whitespace) makes every app refuse it.
  The seed never goes in the repository, a test fixture or a log; the tests use throwaway keys made in the test (`scripts/sign_update_manifest.test.mjs` and the Rust tests share one vector from an all-0x11 seed so the two implementations cannot drift).
- **Two sources.** A check reads `MANIFEST_URL` first. Only if that fails (network, non-200, too large, not a valid manifest) does it read `MANIFEST_FALLBACK_URL`, `https://github.com/GetMoth/Moth/releases/latest/download/update-manifest.json`: the release workflow (P18) must attach the same `update-manifest.json` and its `update-manifest.json.sig` to every GitHub release. Both go through the same `fetch_manifest_from` (signature, then `parse_manifest`), so the fallback is held to exactly the rules of the main address (signed by the update key, size caps, notes match the version, and an installer that is not https or has no sha256 or a bad size is dropped, so nothing installs from it); downloads still check the sha256. `moth_core::update::manifest_from_sources` (pure) decides: a working primary wins and the fallback is never called; a fallback whose version is older than the last good manifest in `update_state.json` is refused, so a stale release cannot replace a newer list or its connector pauses; a fallback of the same or a newer version is a release-time snapshot while the main address is edited live, so `manifest_from_sources` takes the last known manifest and joins its `disabled_connectors` with the fallback's and keeps the higher `min_sync_version`: a pause set on the live list does not lift just because the main address was down; a fallback manifest is notice-only: `update_state.json` records `latest_from_fallback`, the update notice shows with the sentence "Download this update from getmoth.app or GitHub." (`fallback_notice`) and no Update button, and `install_update` refuses with that sentence until a check reads the main address again; when both fail the one error is the primary's plain sentence (no address). One source failing is not a failed check when the other succeeds. The fallback is skipped while Delete all runs (`Wiping::check`), and `check_with` still saves through `save_unless_wiping`.
- **Check.** The routines thread asks once a day (`AUTO_CHECK_EVERY_SECS`) when the device-only switch `check_for_updates` is on; the button asks at most once a minute. State is `update_state.json` in the data folder (last check, last good manifest, last failure, last version whose notes were seen); a failed check keeps the last good manifest. Apart from the anonymous count below, the request sends only a `Moth/<version>` user agent. Failure text never contains the address.
- **Anonymous count (0.1.4, `ACTIVE_COUNT_SPEC.md`).** On by default, no install id, no public stats. What is sent: `p` platform, then `d`/`w`/`m` (first counted send of this UTC day, ISO week, calendar month), `n` (never sent before), `g` (devices in this device's sync group including itself, `1 + sync_peers::peer_ids`, capped at `update::MAX_GROUP` = 5; sent only with `w=1`, `g=0` otherwise, so the server can sum `week_first / g` per row). `update::platform_name(classify(..), flatpak::sandboxed())` names the platform at run time (`windows`, `deb`, `rpm`, `appimage`, `flatpak`, `android`, `linux`); deb and rpm are one binary told apart by `classify`, so `release.yml` carries no platform variable. `update::count_flags(now, &CountStored, devices)` is pure: `None` when today is not after the stored last day (so a clock set back sends nothing until it passes that day), otherwise the flags and the values to store; `count_query` renders them. The four values live in `update_state.json` (`State_.count`, so Delete all removes them with the file), next to `count_off` (the `count_me` switch, default on) and `count_note_seen` (default false). Nothing is sent until `count_note_seen` is true and `count_me` is on. `updates::count_plan` builds the request; the in-memory `COUNT_TRIED_DAY` makes it at most one try per UTC day, so a failed count is dropped, not retried, and does not advance the stored values (`record_count` runs only after a success).
  - **How it goes out.** When the daily check is due, the flags are the query of the primary manifest request only (`manifest.json?p=..&d=..`); `fetch_manifest_from` cuts the query off before it adds `.sig`, so the signature request is plain. The GitHub fallback never carries flags and a day the fallback served is not counted (`Source::Primary` only). With no check due, or `check_for_updates` off, `tick` sends `GET https://updates.getmoth.app/v1/count?<same params>` (`update::COUNT_URL`; user agent `Moth/<version>`, 15 s timeout, no redirects, only a success status counts, skipped while Delete all runs). The manual Update button (`check_for_update`) never builds a plan, so it carries no flags.
  - **Who sends.** Desktop: the routines tick (`maybe_check(.., counting: true)`). Android: `maybe_check` from background work is called with `counting: false`; the count goes only from `updates::on_resume` (`RunEvent::Resumed`, job `count_resume`), the first time the app comes to the front on a new UTC day.
  - **Commands.** `get_count_request` (the exact request line the next count would send, for "See what's sent"; the next UTC day's flags when today is counted; null when the switch is off or nothing would go; shown before the note is answered), `answer_count(on)` (the one answer: sets `count_off` and `count_note_seen` together; the Settings switch, the note's Keep me in / Leave me out, the first-run line's switch, and finishing first run with that line shown all call it, and the note is shown until one of them does); `UpdateView.count_me` and `count_note_seen` feed the Settings Updates row. The values sit in `update_state.json`, not in `SETTINGS_TOGGLES`, so they never sync between devices.
- **Install kinds** (`moth_core::update::classify`): Windows exe, AppImage (`APPIMAGE` set and trusted by `running_appimage`; Nix and deb are checked first), deb (dpkg present), APK (Android). Anything else, including `/nix/store`, is package-managed: a notice only.
- **Update.** `install_update` downloads into `updates/` in the data folder, stops at the size cap, checks the sha256 and deletes a mismatch, then: Windows starts the installer passive (see "Windows passive update" below); AppImage writes `<name>.new` beside the running file and renames it over (restart to use it); deb opens the file with the system handler; APK goes to Kotlin `installApk`, which copies it to `cacheDir/update/` and starts the package installer through the FileProvider (`REQUEST_INSTALL_PACKAGES`; not compiled, not tried on a device). Nothing installs without the Update button. Delete-all removes `updates/` and `update_state.json`.
- **Release notes.** `release-notes/<version>.json` is the one source of a release's text; `moth_core::update` embeds the list and a test checks every file and that the list matches the folder. The format:
  - `version` (`1.2.3` or `1.2.3-pre`; ASCII digits only, each number part at most u64, a pre-release tail of dot-separated non-empty identifiers of `0-9A-Za-z-`, at most 32 characters, `MAX_VERSION_LEN`, the same in `isVersion`). Versions order by semver precedence (`is_newer` / `isNewer`): the three numbers, then a release above its pre-releases, and pre-releases identifier by identifier (numbers by value and below words, words in ASCII order, a shorter tail below), so `1.0.0-rc.2` < `1.0.0-rc.10` < `1.0.0-rc1` < `1.0.0-rc2` < `1.0.0` and an app on `-rc1` is offered `-rc2`. `moth-core/testdata/version_order.json` is the shared table both tests read. `date` (`YYYY-MM-DD`), `summary` (one line, 1 to 140 characters) and `changes` (1 to 30, `MAX_CHANGES`, one-line changes; apps up to 0.1.5 show the first 12 as a flat list of 1 to 200 characters, every change of the release, flat). One line means no line break (`\n` or `\r`) and no whitespace at either end (`is_one_line`; the JS side uses Rust's whitespace set), so the Markdown written from it shows exactly that text. `changes` stays required: an app from before sections shows only it.
  - Optional `sections`, at most 8, each `{ "title": ..., "changes": [...], "theme": ... }`: a one-line title of 1 to 40 characters over 1 to 30 changes held to the same rule. Together they hold exactly the flat list's changes as a multiset (the same texts, each as often, in any order). The What's new dialog shows the sections under their headings; the manifest carries them as written (an app reading it cuts their titles and changes the way it cuts the flat list, see below) and leaves the field out when there are none, so a flat file writes the old shape.
  - Optional `theme` on a section: a theme id from `moth_core::settings_view::THEME_IDS` (`night`, `void`, `arctic`, `sweetheart`, `christmas`, `coffee`, `paper`, `cassette`, `polar`, `crt`, `reef`; paid ones too, since their cards ship in the app). The dialog shows that theme's card beside the section on a soft surface (`.wn-sec[data-pic]`): `app/src/themes/cards/<id>.loop.webp`, or the still `<id>.webp` under reduced motion and the lite tier, 132px wide on desktop, 96px on a phone (under 520px) and 132 `--tv-u` on a TV. An id the app has no card for shows no picture and never errors. A moth-core test checks that `THEME_IDS`, Settings › Look and the cards folder (one still and one loop per theme) agree, and Settings' own allowed values (`repo::settings::SETTINGS_VALUES`) are `THEME_IDS`.
  - The rules are enforced where notes are written: `parse_notes` on the release-notes files and `notesProblem` in `scripts/release_manifest.mjs` (which reads the theme ids from the cards folder) refuse a file that breaks any of them, an unknown theme included. They are not enforced where a signed manifest is read: `parse_manifest` hands the notes to `update::lenient_notes`, the one place that decides what a manifest's notes may carry. Before that, `loose_notes_shape` brings the raw notes to a readable shape: a `date` or `summary` that is missing or not text becomes empty and changes that are not text go; only notes without a matching `version` refuse. `lenient_notes` then reads notes with no change at all as none; a bad date becomes empty, the summary and changes are cut to one line of 140 and 200 characters, only the first 30 changes stay, section titles and changes are cut the same way (40 and 200 characters, spaces collapsed), so a file with a double or trailing space keeps its sections, a section `theme` that is not a string naming a theme this build ships is dropped (the section stays), and sections it cannot read or that still break the rules are dropped whole. So a later release that changes the rules or adds a theme can never make an older app refuse the whole list (and with it the update and the `disabled_connectors` switch).
  - The text outside the app comes from the same file (`scripts/release_manifest.mjs`, `notesMarkdown`): the summary, then each section as a `### title` over its changes as bullets, or the flat changes as bullets when there are no sections. Every text goes through `markdownText`, which first collapses whitespace runs to one space and trims the ends the way the app's `one_line` does (so a stray `\r`, a tab or a four-space indent cannot open a heading, list or code block; checked against markdown-it), then backslash-escapes what Markdown or HTML would read as markup (`` \ ` * _ [ ] < > | ~ # ``, an `&` that starts an entity, and a line start such as `- `, `+ `, `> `, `1.` or `1)`), so the page shows the text as written and a summary that starts with `## ` cannot open a changelog entry. `body --manifest` writes the GitHub release text (that Markdown, then each installer's size and sha256); `changelog --version <v> [--file <path>]` writes `## <v> (<date>)` and the same Markdown into the root `CHANGELOG.md`, newest first: an entry already there for that version is replaced where it stands, a new one goes above the first entry of an older version (`isNewer`, the same order as `is_newer`; a heading that is no version, such as `## Unreleased`, is never older) or last, and a missing file starts with `# Changelog`. So running it twice, or re-running an older version, changes nothing. `readNotes` checks the notes against the cards of the tree it reads (`themeIds(root)`). The output depends only on the notes file. Tests: `scripts/release_manifest.test.mjs`.
  - The changelog shows before Update and once after a new version first runs; a first launch records the version silently. Settings > About's "What's new in this version" always shows the running build's own file: `AboutSection.notes` is `embedded_notes(version)`, never the newer manifest's notes (those belong to Update's dialog) and not `get_whats_new`, which answers only once after an update. With nothing compiled in for this version the button shows the toast "This version has no release notes.", the same sentence the dialog shows for notes left empty and the update row shows for an update without notes (round 8, 2026-12-04).
- **Failure sentences in the user's language (round 8, 2026-12-04).** A failed check stores its English sentence in `update_state.json` `failed` (`update::NO_KEY`, `BAD_SIG`, `UNREADABLE`, `CANT_START`, `UNREACHABLE`, or `answered(status)` built from `ANSWERED`), all `i18n_key`s, and `update::view` translates it when the row is built (`failure_in`), so a language change shows at once and a sentence an older build stored translates too; `failure_in` reads the status back out of an `ANSWERED` sentence, and a sentence no catalogue knows is shown as stored. A signed list that is not a readable manifest is `UNREADABLE` on the row and its parse detail goes to the log only. The install path's errors (download, checksum, size, save, replace, installer, busy, package-managed) are built in the user's language when they happen (`download_verified`, `place_appimage`, `hand_over` take the `Lang`), with any OS error text kept after the colon.
- **Windows passive update (0.1.2, 2026-12-10, `notes/specs/WINDOWS_UPDATE.md`).** The NSIS installer runs as `<installer> /P /UPDATE /R` (`update::WINDOWS_UPDATE_ARGS`): `/P` is Tauri's passive mode (only its small progress window, closes by itself), `/UPDATE` skips the uninstall-before-install that made the old hand-over look like a reinstall (and the WebView2 step), `/R` starts Moth again after a successful install. Per-user installs restore the previous `InstallLocation`, and in passive mode the installer ends a running `moth.exe` of this user by itself, but Moth still closes cleanly first. Toast at the press: "Installing the update. Moth closes and starts again when it's done."
  - **Marker before the spawn.** `start_windows_installer` writes `pending_install` (`update::PendingInstall { from, to, shown }`) into `update_state.json` before it starts the installer, so a failure Moth never sees (a SmartScreen or UAC prompt cancelled after Moth closed, a killed installer, a failed install) is still caught at the next start. A spawn error clears it again and shows "Couldn't open the installer: …".
  - **Grace period.** A thread watches the child for `INSTALLER_GRACE_MS` (2 s, `early_failure` over `try_wait`). Still running or exit 0: Moth exits. A non-zero exit inside the window: Moth stays open, clears the marker, keeps `install_error { version, code }` and emits `update-failed` with "The update didn't install (error N). Press Update to try again."; the app shows it as a toast with Update (6 s) and Settings > Help & about shows the same line as the update row's sub-line (`update::view`, only while the manifest's version is that one) until the next Update clears it. The buttons stay busy through the grace period.
  - **Next start.** `update::settle(running, marker)`: running the target or newer is `Updated` (the toast "Moth updated to N." once, marker cleared), still the version that pressed Update is `Failed`, anything else is `Nothing` (cleared). `take_update_notice` answers once, after the splash and first run are gone (`UpdateBanner ready`). For `Failed` it shows "Moth N didn't install. Press Update to try again." once for 10 s with Update, only when there is still an installer to retry with, and sets `shown`. The Notifications entry (`UpdateInbox.retry`, Update + Later, not hidden by an earlier Later) stays until a newer version runs or Later is pressed; Later (`defer_update`) drops the marker. Update on either goes to Help & about and starts the install there without the What's new step (`shell/updateRetry.ts`). No banner.
- **Busy guard.** An `AtomicBool` keeps checks and downloads from overlapping (no lock-table row needed).
- **Sync compatibility (`moth_core::sync_compat`, `sync_peers.rs`).** Each build speaks a `SyncLevel { version, min_reader }`: `SYNC_VERSION` (= `CURRENT_SCHEMA`; a test keeps the chunk `FORMAT` at or below it) is the newest sync version it reads, `MIN_READER` (1 today) the oldest that reads what it writes. Raise `MIN_READER` only in the release whose writer starts writing what older builds cannot read (a new chunk format, keyed set values once `WRITE_KEYED` flips); readers ship a release earlier (A02). Devices say their level in the LAN hello (`sync`, same protocol 2; absent means a build from before the advert, taken as the baseline 1/1) and in a sealed `moth-about` file in their own folder of a shared folder (XChaCha20-Poly1305 under the sync key, AAD `moth-about-1|<device>`, written only when missing, unreadable or different; not a chunk name, so every build's chunk listing skips it). `sync_peers::note_level` keeps it as `peer_sync:<device>` in the install ledger (dropped on forget; a LAN hello without it clears it, a missing or unreadable folder file changes nothing). Drive does not carry the advert yet (it is hidden behind its feature); a LAN-only device reached only through a relay is judged by the baseline. The rule (`sync_compat::judge`): this device must update when the peer's `min_reader` is above this build's version or a chunk of it could not be opened (`peer_format:`); the peer must update when its version is below this build's `MIN_READER`, or below the manifest's `min_sync_version` once this build meets that floor. Nobody is refused: skew never damages data because what cannot be read waits (a newer chunk format pauses only that device, unknown set values stay unapplied, unknown fields pass through; A02, A17), and LAN still refuses another protocol version (A18). It is told, calmly and with no dismiss: `UpdateView.sync_strip` (the strip under the top bar) says "Update Moth to keep syncing with <device>" (or "with your other devices" for several, or below the manifest floor) with an "Update Moth" button to Settings > About only when this install can update from here (`UpdatePhase::Available`), and on the other side "<device> needs an update" with no button; this device's own update comes first. Settings > Devices says which side updates ("This device needs an update" / "A device needs a newer Moth") and marks the row. Today every build is 1/1, so nothing shows until the first bump. Compaction and packed pieces needed no bump: `src/sync/repack_tests.rs` has a device without the advert read a compacted, packed stream whole (before and after it saw the small chunks) and a compacting device read and compact an un-updated device's stream without taking anything twice, with no strip on either side, the strip naming the old devices once `MIN_READER` is raised and turning on at the old device when a peer's advert asks for a newer reader while data still arrives.
- **Check state and the fallback.** Every load-change-save of `update_state.json` goes through `updates::edit` under `STATE_LOCK` (the check, `record_count`, `answer_count`, Later, What's new, the install markers), so a count answer and a finishing check on two threads cannot overwrite each other; the fetch itself runs outside the lock. `check_with` reloads `update_state.json` after the fetch and writes only `last_checked`, `latest`, `latest_from_fallback` and `failed`, so a "Later" pressed during the fetch survives. A fallback manifest of the same version as the known one returns the known manifest (`Source::Known`) and leaves `latest_from_fallback` as it was; only a strictly newer fallback replaces it (and is then a notice only). The unit tests that touch the `REMOTE_OFF` static hold a test-only mutex (`serial()`).
- **Release workflow** (`.github/workflows/release.yml`, P18; written, never run yet). Runs on a pushed `v*` tag, or by hand (`workflow_dispatch`) for an existing tag. Every job checks out `refs/tags/<tag>`, so a branch or commit of the same name is never built in its place. `preflight` checks with `scripts/release_manifest.mjs check-tag` that the tag equals the version in `tauri.conf.json`, `Cargo.toml` and `app/package.json` and that `release-notes/<version>.json` passes `validate_notes` and is embedded, and refuses while `UPDATE_PUBLIC_KEY` is the placeholder. `windows` builds the NSIS installer like the CI `windows-installer` job; `linux` builds the AppImage and deb on Ubuntu 22.04 (older glibc). Both stamp the build with the commit the tag points to (`git rev-parse HEAD` after checking out the tag), not `github.sha`, which on a manual run is the head of the branch the run was started from. `publish` runs in the `release` environment: it fails first if the secret `MOTH_UPDATE_SEED` is missing (the value is never printed; Actions masks it), writes `update-manifest.json` (`release_manifest.mjs write`: version, the release notes, and per installer its kind, `https://github.com/<repo>/releases/download/<tag>/<file>` address, sha256 and size; no `disabled_connectors` or `min_sync_version`, which are set on the live list), signs it with `sign_update_manifest.mjs sign`, checks it with `verify` against the key compiled into that tag, adds `LICENSE.txt`, `THIRD_PARTY_NOTICES.md` and `SHA256SUMS.txt`, and attaches everything to a **draft** release (an already published release is refused). Nothing is deployed from `release.yml`. Publishing the draft starts `.github/workflows/mirror.yml` (also by hand with `workflow_dispatch`, where `dry_run` defaults to true: it builds and signs but uploads nothing). It runs in the `release` environment, needs `MOTH_UPDATE_SEED`, `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`, refuses a draft or pre-release, downloads the release files, verifies the GitHub manifest, writes a second manifest whose addresses are `https://updates.getmoth.app/releases/<tag>/<file>`, signs it, checks that it names the same versions, sizes and hashes, then uploads with wrangler to the R2 bucket `moth-updates`: the files first, `v1/manifest.json` and its `.sig` last, and only when the tag is the latest release (so an old tag never rolls the live list back). It then fetches the host and compares. The app reads `updates.getmoth.app` first, so a stale `v1/manifest.json` there hides a newer GitHub release: never publish a release without the mirror running, and check `curl https://updates.getmoth.app/v1/manifest.json` shows the new version. **Android APK:** `release.yml` builds no APK; it is built by hand (`scripts/android-release.sh`). The mirror adds an `apk` asset when the release holds exactly one `*.apk`, and its manifest must match the GitHub one, so attach the APK to the **draft** and re-write and re-sign `update-manifest.json` with `--asset apk=...` (seed in `~/.config/moth/update_seed.hex`, `sign_update_manifest.mjs sign --seed-file`, then `verify`) and update `SHA256SUMS.txt` before publishing. A manifest with no `apk` asset gives Android nothing to update to (0.1.2 shipped that way and was fixed after the fact). `moth-core/tests/release_manifest.rs` parses the script's output (fixture `moth-core/testdata/update_manifest_release.json`, kept equal by `scripts/release_manifest.test.mjs`) with `parse_manifest`. To cut a release: bump the three versions, add `release-notes/<version>.json` and its `EMBEDDED_NOTES` entry, merge, tag `v<version>` on `main` and push the tag; review and publish the draft.

## v22 Phase A: Settings, connector row, small notices

- **One connector line.** `moth_core::connector_state` derives a `ConnectorLine` (state, tone, text, one action, `sync_now`, Why copy, inbox item) from plain inputs: connected, off by the person or by the manifest, a sign-in that ran out, a locked keyring, last sync age and last error. Dates and "now" are arguments. The store rows and the four experimental rows both carry it, and `app/src/screens/settings/ConnectorLine.tsx` is the only renderer. Only the first row on screen with a Reconnect gets the lit button (`litId` in `StoresSection.tsx`; `ExperimentalRows` is told when one is taken). A line older than an hour shows the quiet Sync now; "keeps failing" means an error with a last success of a day or more ago.
- **Remote off switch.** The update manifest may carry `disabled_connectors`. `updates::prime` (at start) and every check store it in the `REMOTE_OFF` static; `repo::connector_off` answers remote-or-user for the four experimental connectors and the Stores rows read the same answer ("Paused by Moth"). A `Mutex<Vec<String>>` held only to copy the list (lock table row).
- **Update inbox.** `UpdateView` carries `checked_line`, `inbox` and `sync_strip`. "Later" is `updates::defer_update`, which stores `later_at` in `update_state.json`; `still_later` hides the item for 24 hours, so it returns with the first daily check after that. `min_sync_version` in the manifest above this build's sync version raises the strip; the strip has no dismiss and shows until Moth is updated. Peers on another version raise it too (see "Sync compatibility" under Updates).
- **Handle.** 3 to 30 characters of letters, numbers, dots and underscores, no dot at either end (`profile::check_handle`); `set_handle` saves it and the app mirrors the rule in `screens/settings/handle.ts` to keep Save dim.
- **This device only.** `device_settings::CHIP_KEYS` lists the 11 settings that show the chip ("Other devices keep their own setting."); `OptionRow.device_only` is built from it. A test keeps the list inside the device-only lists.
- **Devices summary.** `settings_view::devices` takes `DevicesIn` (this device, last pass age from `device_sync::last_ok_secs`, peers, pending twin decisions). A peer whose clock runs 2 minutes or more ahead gets a `ClockHint` with a per-platform "How to fix" note. There is no peer registry yet, so real builds list only this device; the phone and Deck rows and the hint are fixtures.
- **Links.** `open_link` opens an https address in the browser and refuses anything else.
- **Frontend only.** The tracking toast (`shell/useTrackingToast.ts`: five seconds, Undo stops the session, "Not this game" opens the Swap list and the session keeps running, View and X on a controller), the Android usage-access explainer (`dialogs/UsageAccessDialog.tsx`, opened by Grant in Phone games), the Deck hint row and the Sent reports View button are React over existing commands.

## Sync status screen (v22 Phase B, `sync_peers.rs`, `sync_screen.rs`, `moth-core/src/{sync_status,decision_view}.rs`)

`moth_core::sync_status` is pure: per-device state (`peer_state`: paused, then far behind at 1000+ changes or
3+ days unseen with changes held, then waiting at 24 h unseen with changes held, then syncing, behind, ok),
the overall dot (paused, empty, syncing, waiting, far behind, folder missing, syncing, ok), device names
(`default_names`: profile name plus device type, duplicates numbered), chips, facts and the forget dialog text.
`sync_screen::build` gathers the facts (impure) and `get_sync_status` answers a `SyncStatusView`.

- **Peers** are the distinct devices in `event_log` and `event_held`, minus our own ids, the legacy `origin`
  and forgotten devices. The `devices` table is legacy and not read.
- **The ledger** is `install` keys: `peer_seen:<id>` (last reached), `peer_vec:<id>` (the version vector from the
  last LAN hello), `peer_name:<id>` (a rename), `peer_forgotten:<id>` and `this_device_name`. `lan_sync` writes
  the first two after a successful exchange (`sync_peers::note_reached`).
- **Real vs estimated.** LAN peers' "behind by N" comes from the stored vector. Folder peers have no
  acknowledgement, so it is the count of our events newer than the peer's last chunk, and "last seen" is the
  newest chunk it wrote (its activity, not its last read). Pass progress ("12 of 340") is not tracked yet.
- **Forget this device** (`forget_sync_device`) stops syncing with that device only: its folder chunks are
  skipped at ingest, the LAN answers its hello with its own hello and ends quietly (nothing is offered or taken), it leaves the list, and its past events
  stay. Without "Also change sync code" it is not a revoke: a device that still holds the code can pair again
  (entering a code clears every forgotten mark). Changing the code (`rotate_key`) makes a new key and removes this
  device's own files from the shared folder; other devices' old-key files, and all old-key files on Drive, stay, so
  a removed device that still reaches the folder can open what it already had, and nothing newer.
- **Shared folder** extras: `detected_folder` looks in the home folder for Dropbox, OneDrive, Google Drive,
  Syncthing, Sync, Nextcloud and iCloudDrive (never on Android); `sync_use_detected_folder` adopts it.
  `sync_network_toggle` turns listening on or off and keeps the saved peers.
- A LAN server that cannot start its pass (turn busy for 5 s, repair pause) still sends its hello before closing, and a hello it refuses (same device id, older or newer protocol) is answered with the server's own hello first, so the dialler reports Unreachable, SameDevice, PeerOlder or PeerNewer instead of NoAnswer ("different sync codes"). The dialler waits at most 5 s for its own turn before sending its hello, inside the server's 10 s `HELLO_WITHIN`.
- **Which step failed** (`moth_core::sync_failure`). `sync_now` answers `failures` next to the old `problems` lines. A failure is a step (`reach`, `send`, `receive`, `merge`), a reason code, the transport (`via`), the device id when known and a detail; the chip ("Couldn't send") and the plain sentence are worded in `sync_failure::describe` only. The steps follow a pass: reach is the shared place or the peer (folder missing, Drive listing or sign-in, a peer's `Fault`); send is `export_all` failing to write; receive is what `import_chunks_at` could not take from a device (damaged file, unreadable file, newer format), kept per device in `Report::trouble`; merge is received changes that could not be stored or applied (`imported.failed`, `finish`, a device import erroring on the local database). `device_sync::at` tags an error with its step through `StepError`, which prints as the error it wraps, so the old problem text is unchanged; an error with no step has no failure and shows only as a problem line. Network failures carry the peer's address as `detail` because the pass knows no device id for it. The page keeps the failures of the last Sync now only. Dev: `?syncfail=1` (or `reach`, `send`, `receive`, `merge`) makes the fixture report them, from `app/src/api/fixtures/sync-failures.json`, which `sync_failure` tests write.
- `device_sync::pass_running()` counts running passes (a `PassGuard` field); no new lock.
- **The last sync's problems stay** (2026-12-09, `sync_problems.rs`, `moth_core::sync_failure::{after_pass, problems_view, fix_for}`).
  Each pass's failures are kept in the `install` row `sync_last_problems` (a `LastSync`: when, and the raw
  failures). `sync_now` passes over every way, so it replaces them all; the background folder and Drive
  loops replace only their own way's (`after_pass`), so a clean folder pass never hides a network problem.
  A clean pass leaves no row. `get_sync_status` answers them as `last_problems` ("Last sync had 3 problems",
  "Today, 21:04", each failure worded in the current language with device names from the roster), and the
  bell turns that into one lasting item until a sync goes through. This overlaps audit finding S3, which
  Moth Main fixes separately in moth-public: if both land, keep this record (it survives a restart and a
  page reload) and drop the frontend-only copy.
- **Next steps** (`fix_for`): folder missing → Choose the folder again (`pick_folder`); Drive sign-in →
  Sign in to Google Drive (`sign_in`); different code or unpaired → Pair again (`pair_again`); a damaged
  file from a folder device → Ask {device} to send again (`ask_resend`); passing faults → Sync again. An
  older or newer Moth and a newer format have no button: the sentence already says what to update.
- **Unpaired.** A device whose chunks do not open and whose `moth-about` file is there but opens under
  another key wrote under another sync code, so its damaged-file trouble becomes `unpaired`
  (`sync_failure::refusal_reason`). Without an about file it stays `file_damaged`.
- **Ask to send again** (`ask_sync_resend`). Only the shared folder can carry the ask: this device writes
  `moth-resend-<peer>` (the Unix time) into its own stream folder. On its next folder pass the peer finds the
  ask addressed to it (`answer_resend_asks`, before `guard_own_id`), and when it is newer than the last one
  it answered (`resend_answered:<asker>`) it deletes its own-chunk sweep keys, which restarts the sweep over
  its chunks in the folder; the sweep seals a damaged chunk again from its local log. The asker removes its
  ask once a pass reads that device without trouble (`withdraw_answered_asks`). Drive and network failures
  offer Sync again instead.


## Pairing (v22 Phase D2: `pairing.rs`, `pair_discovery.rs`, `pairing_app.rs`)

The pure parts (code, offer expiry and tries, SPAKE2 exchange and sealed channel, merge-preview counts, device naming, the view and its copy) are `moth-core/src/pairing/`; the protocol is in `SYNC_SPEC.md` ("Pairing flow"). Here:

- `pairing.rs` is the engine: `Session` runs one pairing on threads behind an `Effects` trait (clock, own LAN addresses, discovery, advertising, key read, key adoption, the ledger work after success), so two sessions are tested against each other over loopback with fake effects. The offerer listens on its own ephemeral TCP port only while the Showing screen is open; the joiner tries the QR addresses first and browses mDNS only when the QR carries none, for `CONNECT_WITHIN` (30 s). The offerer's accept thread serves one connection at a time, so the first frame has its own 3 s deadline (`FIRST_FRAME`); a silent host costs no try and frees the thread after that. A try is counted only when authentication fails. The session ends when a step times out (10 s per message), after 15 minutes, on Cancel, or when the dialog closes. The key is read inside `key_to_give` only when both people have pressed Combine (the giver has sent and received `Combine`; the receiver adopts only after sending its own) and is never logged: `Message` has a hand-written `Debug` that prints `Key(..)`.
- `pair_discovery.rs` is mDNS (`mdns-sd`): `Advertiser` (random instance id, TXT `v=1` and `k=<kind>`) and `browse`; `LanNearby` implements the D1 `NearbyProvider` and shows device type only. Nothing is advertised outside a Showing screen.
- `pairing_app.rs` holds the one open session (`SESSION`, a `Mutex<Option<Arc<Session>>>` held only to clone or swap the handle) and the commands `pairing_open(mode)`, `pairing_status`, `pairing_join(text)`, `pairing_act(action)`, `pairing_scan` and `pairing_open_camera_settings`. The page polls `pairing_status` every 0.9 s; the view is `None` once the dialog should close. After a finished pairing (or an already-paired match, which merges nothing) `settle` clears only that device's own forgotten mark (`sync_peers::note_paired`; entering a sync code through `sync_enter_code_now` is what clears them all), saves the numbered name (the device's own roster entry is not counted as taken, and a name already chosen is kept), adds `ip:47210` to the LAN peers, turns LAN listening on and a short-delayed thread runs one LAN pass, on the joiner only so the two devices never dial each other at once.
- Android: a scan that could not start or was refused (`denied`) offers "Try again" and "Enter the code instead"; the Android settings page cannot repair a scanner that did not start, so the screen no longer opens it (decision 310 revised 2026-10-28; `openCameraSettings` stays as an unused bridge call). `scanPairingCode`, `openCameraSettings` and `multicastLock` go through `android_bridge`; off Android a stub module in `pairing_app.rs` answers "no camera" so the typed code is offered.
- Pairing through a shared folder (0.1.4, PCs and Decks; `device_sync/folder_pair.rs`, protocol in `moth_core::pairing::folder`). The same 8-character code and ten minutes as network pairing, no QR, with files in `<folder>/Moth/moth-pair/` as the transport: the showing device writes `offer-<id>.json` (its SPAKE2 message, its device id, the expiry), the joining device answers `join-<id>.json` (its SPAKE2 message and a sealed Hello, the key confirmation), and the showing device answers `answer-<join>.json` with its Hello and the sync key sealed under the SPAKE2 channel, or `wrong`/`closed`/`cancelled` in clear. A reader of the folder sees only SPAKE2 messages and sealed bytes, so the code cannot be tried offline; a writer gets the same five online tries (`Offer`), and a join that does not parse spends none. Each side deletes what it read (joins by the shower, answers by the joiner, the offer when it is used, expired, dead or cancelled); a show sweeps this device's own older offers and every file more than `ANSWER_GRACE_SECS` (2 min) past its expiry. Sync-tool delays and copies: files are matched by the ids inside, not by name, a join id is answered once and its copies are deleted, the joiner keeps looking for an offer for 2 minutes and waits for an answer until 2 minutes after the expiry. Commands: `folder_pairing_open` (the choice, for the chosen folder; refuses without one), `folder_pairing_show`, `folder_pairing_join(code)`, `folder_pairing_status` (one look at the folder; the page polls it) and `folder_pairing_cancel`, each answering a `PairingView` built by `folder_view` (`Showing`, `Connecting`, `Paired`, `Wrong`, `Expired`, `SelfScan`, `Cancelled`, `Unreachable` with no code yet or the folder missing). The join uses the chosen folder (the page never supplies a path). After success both sides name the other device (`settle`, as network pairing does without an address); the joiner adopts the key through `adopt_key` and runs one folder pass.

### Sync review round 7 notes

- Pairing: a malformed frame, a wrong protocol byte or a bad SPAKE message is `Lost` (no try is spent); a joiner read timeout is `Lost` and only a stream closed before the reply is `Wrong`. A device with this device's own id gets the "own code" step instead of a silent close. The announcement (and with it the Android multicast lock) is withdrawn when the code is used or expired, and `show()` withdraws the old one before advertising anew so the lock is not released after it was taken. There is no update-Moth string in the pairing copy, so a protocol mismatch reads as lost.
- Only the joiner runs the immediate pass after pairing (`sync_peers_quietly`, which records no refusal problem); the showing side just listens, so two devices never dial each other at once and wait on each other's pass turn.
- `settle` does its writes in one `db::write` with `store_peers` (no DNS check for an IP). Each saved address is stored with its device id (`peer_address:<addr>`), and Forget this device drops those addresses. `note_paired` clears only that device's forgotten mark.
- The sync status screen reads the sync code with `existing_key` (never creates it) and skips the read while the keychain back-off is active, so a poll cannot re-arm it; `key_tail` is `None` when there is no readable code. `export` checks the shared folder before computing pending events. `release_due` leaves held events of forgotten devices in `event_held`.

### Sync review round 8 notes

- The Android multicast lock is counted in Rust (`hold_multicast` in `pairing_app.rs`): the advertiser, a pairing browse and the first-run `LanNearby` glance each hold it, and `multicastLock(false)` is sent only when the last holder lets go, so one finishing does not drop the lock under another. The Kotlin lock stays non-reference-counted.
- A joiner that gets `Wrong` from one address found by mDNS skips that announcing device's remaining addresses (same mDNS instance; each QR address is its own instance) and tries the next device; a `Lost` on one address moves on to the next address. If no address accepts the code and at least one answered wrong, the screen shows wrong (it does not loop, since each wrong answer spends a try on the offerer).
- A dead code (five wrong tries) shows as Expired. `use_code`, `note_wrong`, `set_peer` and the announcement withdrawal each act under a single lock and only when the session's `attempt` is still the one that started them, so a stale thread cannot spend or kill the next code.
- The LAN hello (`held_for_hello`) lists forgotten devices and their pre-log streams (`origin-<id>`) as held to `u64::MAX`, so a peer does not resend chunks that `take` would drop on every pass.

### Sync review round 9 notes

- A peer that claims `u64::MAX` (the forgotten marker, `moth_core::events::lan::FORGOTTEN`) for this device's own id has forgotten this device: `peer_holds_more_of_ours` ignores it (it is not a copied install) and `peer_forgot_us` ends the exchange quietly on both the accepting and the dialling side, with no problem recorded and nothing switched or imported.
- `converse` settles a known pairing once, before the merge loop (round 21 replaced the key fingerprint with a MAC proof, see below). An `AlreadyPaired` message arriving inside the loop is always `Lost` and nothing is saved. `settle_known` stores the final name like `finish_paired`, under the attempt check.

### Sync review round 10 notes

- A LAN exchange between devices in a forgotten relationship (either one forgot the other) ends quietly on both sides: the accepting side binds the dialler's nonce and answers with its hello (which carries `FORGOTTEN` for the forgotten device) before ending, and the dialler treats a forgotten peer like `peer_forgot_us` (`Ok(None)`, no error, no problem recorded, nothing imported or switched). Without the reply the dialler saw no answer and recorded a daily "different sync code" problem.
- Going back to the code from the own-code screen returns to the old code only while its offer is valid and its announcement guard still exists; otherwise a fresh code is shown.

### Sync review round 21 notes

- **AlreadyPaired proves the key with a MAC.** `Hello` no longer carries a key fingerprint: it carries `keyed` (this device holds a sync key) and a fresh 16-byte `nonce` (hex), and `PAIR_PROTOCOL` is 2, so a version 1 device is refused as another pairing version (the user sees the same screens as before). When both sides are keyed, `converse` sends `Message::Proof { mac }` and reads the peer's within the usual 10 s. `moth_core::pairing::proof::Transcript` builds the proof: HMAC-SHA256 (written over `sha2`, checked against the RFC 4231 vectors; no new crate) under a subkey derived from the sync key, over a domain label, the sender's role, `Channel::binding()` (a hash of the session's own channel key), both device ids and both nonces. The check is constant time. A proof that verifies settles as already paired on that side; one that does not (different keys, a proof reflected back, from another session or with a changed id) falls through to the normal merge flow, not an error. Nothing stable about the key crosses the wire any more. `Local` holds the `SyncKey` instead of a fingerprint. The offerer and joiner each settle on their own verification, so no `AlreadyPaired` message is sent; the variant stays only so an old or hostile peer's one is rejected as `Lost`.

**No dead ends (2026-12-10, `install-pairing-wins`).** A router that blocks multicast used to leave two desktops with only "Try again", which searched the same way again. Now:
- The code screen has "Show this device's address" (the first IPv4 address the code listens on). It stays hidden until asked, so a shared picture of the code carries no address (the page test "no screen puts the key or a full address in the text" still holds).
- "Can't reach" offers "Type its address". `Cmd::TryAddress` (`address:<text>` from the page) joins again with the typed code at that address: `moth_core::pairing::typed_address` takes a local IPv4 address with or without a port and, without one, tries every port in `PAIRING_PORTS`. IPv6, names and public addresses are refused with "That isn't a local address…", because the listener is IPv4 only and a typed address must not reach the internet (the QR rule).
- A scanned QR whose addresses are stale (a VPN or container interface, a changed lease) now falls back to the network search after one round instead of failing.
- The other device cancelling shows "Pairing stopped" with its name (`PairingStep::Cancelled`) instead of the dialog vanishing; the showing device losing the connection after the code was accepted shows "The connection dropped" (`Dropped`) with "Show a new code", not "This code has expired". Five wrong tries still read as expired, with the reason in the body (`too_many_tries`).
- "Show a new code" and "Back to my code" return the error when the code can't be shown, instead of doing nothing (`Session::act` returns a `Result`).
- On a phone, "Pick a folder" is hidden on "Can't reach": the Android folder picker returns nothing, so it was a button that did nothing.
- Not changed: "Pick a folder" on a desktop still closes pairing without exchanging the sync key, so the two devices only sync through the folder once the same key is set (Settings, Sync, "Use another device's code"). A merge that loses the network silently still waits up to `SESSION_WITHIN` (Cancel works).

Manual addresses in Settings, Sync (`lan_sync::resolve_all`) accept a bare IPv6 address (`fe80::1`) and a bracketed one without a port, both on the sync port; before, `fe80::1` was read as host `fe80:` port `1`.

## IPC review round 1 notes

- **`art://` names.** Besides the character and extension allow-list, a name whose stem is a Windows
  reserved device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`, any extension) is a 404 on every platform.
- **Share images.** `copy_share_image` reads the PNG header first and refuses a side over 8000 pixels or more than
  32 Mpixel in total before the pixel buffer is allocated.
- **Drive sign-in.** The loopback listener answers a request carrying another `state` with the "did not get a
  sign-in" page and keeps waiting until the deadline; only the matching state (code or Google's refusal) ends it.
- **Parked (needs a design decision).** Async write commands (`play`, `set_emu_default`, ...) write outside the
  writer queue; the login windows are registered with the `art://` handler though they never show covers.


**Blocking HTTP commands.** `check_for_update`, `install_update`, `drive_connect`, `send_report` and `set_sgdb_key` are `async` commands whose body runs in `tauri::async_runtime::spawn_blocking` (like `set_store_key`): `reqwest::blocking` on a Tauri async worker panics in debug ("Cannot drop a runtime in a context where blocking is not allowed") and in release holds a worker for the whole download. The SIGHUP/SIGINT/SIGTERM handler uses `glib_unix::unix_signal_add` (glib-unix 0.22; gtk-rs moved it out of glib) returning `ControlFlow::Continue`, so a second signal during a slow exit is still handled.

## Launch review notes

- **Reads under the lock.** The watcher tick re-reads the games Moth started inside the live lock (`tick_now`), and a restart reads them inside `recover_after_crash_with`, so a game started between the poll's first look and the tick is not ended as gone.
- **Booting games.** Appids in `launcher::awaiting()` are dropped from the name matches and from `pid_appid`, so `umu-run .../Game.exe` cannot open a session before the real program runs.
- **Launched games are always recorded.** `Observation.launched` lets the tick start a `Launched` session for a game Moth started even with "Detect games" off, after its first session ended; idle and exit blocks still apply. With detection off a user-stopped game's exit block is released by pressing Play again.
- **Restart bound.** `LiveState.last_tick` (serde default, so old saved state reads) bounds a gone session's end when there is no heartbeat.
- **Helpers.** `launcher/follow.rs` matches helper names on the file stem (`.exe` ignored) and also by process name; the watcher refreshes each process's exe (`OnlyIfNotSet`). The list has the Firefox child names and the truncated 15-character crashpad name.
- **Undo guards.** The undo of Stop-and-save checks, restores and saves in one `db::write` under the live lock. `proton_run::put_back` refuses while `launcher::prefix_in_use` says the prefix runs a game.
- **Failed watcher thread.** `launcher/spawn.rs::abandon_start` removes the `started()` entry and kills the child when the waiter thread cannot start.
- **Persist errors.** `apply_noting` notifies the frontend before it returns a save error.

## Core review round rules

- **Phone fold.** An open entry older than 24 h (`STALE_OPEN_MS`) is dropped; a second `Resumed` for an open package restarts the open start; at equal milliseconds `Paused` sorts before `Resumed`.
- **Rewind scope.** `rewind_view::validate_scope` accepts years 1970-9000 and months 1-12.
- **Long sessions.** Answers are keyed by the session's row id (two rows can share a start); `answered` holds row ids.
- **Planner.** Negative session minutes count as 0 in the planner's maths.
- **Merge.** A merged session's minutes are the smaller of its span and the sum of its parts. `year_edit` takes minutes from the resolved instants, not the stored text.
- **Update retry.** `unofficial::may_retry` treats a negative time since the last failure (the clock was set back) as the wait being over.
- **Focus switch.** `LiveState::switch_to_focused` is off while detection is paused. `start_launched_running` steps aside when a focused, running, unblocked game that Moth did not launch can be taken by `start_detected`.
- **Month offsets.** `year_view` clamps a month offset to `-MAX_MONTH_OFFSET..=0` and `shift_months` falls back to the same month instead of panicking on an out-of-range date.
- **Year merge.** `year_edit::merge_plan` caps the summed minutes at the span from the earliest start to the latest end.
- **Update check.** `update::check_due` treats a last-check stamp in the future (clock set back) as due.
- **Phone cursor.** `phone_usage::fold` repeats until no returned session straddles the cursor (start < cursor < end), moving the cursor to the smallest such start each pass, so the next read cannot produce an overlapping duplicate.

**Review loop 3 notes (watcher and live).**
- `Observation::focus_from_window` is true only when `focused` came from the window in front, not from the busiest-game tie-break. A launched game's restart (`start_launched_running`) steps aside only for a window-focused detected game, so CPU alone never takes over a launched game.
- `Started::root_exited_at` records when the started program exited. `forget_finished(sys, snapshot_at)` forgets an entry only when its root exited before the process snapshot was taken (the instant is taken just before `refresh_processes`), so a snapshot older than the exit cannot call the tree gone. The watcher start path runs `forget_finished` once and the crash recovery reads `running_now` under the live lock.
- `UndoEntry::LiveStop` carries the cloud device that ending the session took, so undoing a stop too short to save (no row) still puts the device back.
- `merge_plan` orders and caps by epoch seconds (`Piece::start_epoch`/`end_epoch`), so a clock change inside the merged span is not counted as play.

## Review-loop notes (token refresh, year merge, Android save, update script)

- `fetch::refresh_token` compares the disconnect generation on every failing exit (400/401, transport error, non-success status) and a vanished saved sign-in; if a Disconnect or re-sign-in moved it, the result is `Refresh::Moved` so the sync is not recorded as failed and no data-dir path reaches a toast.
- `year_edit::merge` falls back to the end row's parsed start plus its minutes (instant-based, like `split`), not the naive local `plan.end`, which is an hour off across a DST change.
- `data_io::write_picked` (Android fallback without truncate) checks for a longer old file before `write_all`, so a refused save leaves the previous file intact.
- `scripts/update.sh` matches the installed profile element to the checkout by exact path (scheme and `?query` stripped), so a sibling like `code-wt` is not taken for `code`.

- **Backup settings values.** The `SETTINGS_VALUES` branch of `backup::restore_settings` cannot run today (the table is empty); it is kept so a backup that carries value settings from a later version restores as the format already allows.

## Remembered choices

Nenad's rule (2026-10-30): when data conflicts or is unclear, Moth asks instead of deciding, then offers to remember the answer so the next one is automatic. `moth_core::choices` is the pure part: a closed `ChoiceKind` list (one per conflict type, added as each conversion lands), scope strings (`*`, `game:<appid>`, `pair:<a>|<b>`, `account:<id>`, `process:<key>`, wrapped as `device:<id>|<scope>` for kinds that are about this computer only) and `resolve`, which looks through the scopes most specific first and ends at `*`. `choice_rules(kind, scope, choice, decided_at)` holds the saved answers as a synced set family (`set_events`, unprofiled like `ignored_processes`); `choice_rules.rs` lists, remembers, forgets and resolves them. A producer computes the conflict, calls `resolve`, applies a saved answer or raises a question; what `choice` means is the producer's. Open questions (`choice_questions`) and a 90-day journal of what Moth decided on its own (`auto_choices`, each with an optional undo payload) are local tables in `choice_questions.rs`. `choice_commands.rs` exposes them: `get_choice_questions`, `answer_choice` (validates the option and the offered scope, saves the rule, then `choice_apply::apply` does the producer's work), `get_remembered_choices`, `forget_choice` and `undo_decided`. The Needs-you items (`useChoiceInbox`) open a "Just this time / one button per offered scope" step (`RememberChoiceDialog`), and Settings > Data lists the rules ("Ask me again") and the journal ("Undo"). Each conversion adds its `ChoiceKind`, its producer and its arm in `choice_apply`.

### Remembered choices: the reader's language (2026-12-05)

A question is worded when Notifications reads it, not when it is raised. Each producer keeps the facts its wording
needs in the row's `context` (the game's appid, the minutes, asleep or idle, the copies and their minutes, the
folder or spreadsheet name and the candidate games), and `choice_questions::pending` hands them to the kind's
`reworded`, which calls the pure wording in `moth_core::choice_words` with the reader's language. Game names are
looked up again at that moment. The journal under Remembered choices stores a `choice_words::Decided` record as
JSON in `auto_choices.text`; `view` words it in the reader's language. The saved rules read through
`choices::rule_row`, which names the answer (`choice_words::answer_label`) and the game instead of the raw ids.

Rows from before keep showing: a question raised before its context carried the facts (gap, placed, stream,
overlap, CSV, folder and lost-play questions) is shown as it was stored, in the language of that time, until it
is answered or withdrawn; exit, launcher, Proton, PlayStation account, restore and several-games questions are
worded again from what their old context already held. A journal line stored as plain English text stays as it
was written. No migration: both tables already hold JSON or text, and a record tells itself apart by parsing.

### Remembered choices: several games running (conversion 1)

With nothing in focus and no busiest game, `LiveState::tick` no longer starts the alphabetically first running game. It starts nothing and returns the candidates in `TickOutcome.undecided`; `Observation.preferred` carries the game a saved answer names. `choice_several.rs` resolves that answer (every pair of running games, most specific first, then `*`; the answer only counts if that game is running), raises or takes back the one open question per poll, and journals the pick. Answering starts the chosen game from that moment through `Action::StartChosen` if nothing else is recording, so the time before the answer is not counted.

### Remembered choices: restore session conflicts (conversion 2)

A restore never overwrote a session already here with the same game and start, even when the backup had a different length. `moth_core::data_io::differing_duplicates` finds those (more than a minute apart, backup end readable); `choice_restore::settle` runs inside `backup::restore`. A saved `restore_conflict` rule (`*`: `keep` or `backup`) settles them; with none, the restore keeps what is here and raises one question for the whole file ("Keep what is here" / "Use the backup's"). Using the backup's lengths goes through `update_session_by_id` and is journaled with the sessions' earlier rows, so "Decided for you" can undo it exactly.

### Remembered choices: the PSN account guess (conversion 3)

A PlayStation reconnect whose sign-in carries no account id (or the stored one is missing) used to decide "another account" when fewer than 80% of the known titles were listed, and then deleted `psn_minutes`, the PlayStation `owned_games` and the history. Two known ids that differ are still treated as another account without asking, and a list holding at least 80% of the known titles is still the same account. Only the guess that the account is *not* the same is a question now: `unofficial_connectors::finish_psn_connect` changes nothing, `choice_psn::ask` keeps the fetched list in the question's context, and the connect call says so. The refresh token is already saved by then, so `sync_psn` answers `Failure::Waiting` with the same sentence (shown on the row, not counted, no network call) while `psn_account:pending` is open; the check is one `SELECT EXISTS` and a database error fails the pass. The question keeps `readAt`, and the answer applies the list at that time. Answering runs `finish_psn_connect_as` with that stored list (same: keep the baselines and record the gap; other: start over). A saved `psn_account` rule (`*`: `same` or `other`) answers without asking.

### Remembered choices: placed vs recorded (conversion 4)

Store hours the person placed on a day (`source = "store-hours"`) used to be cut automatically when Moth later recorded play on that day. Which of the two is right is the person's, so `placement::reduce_placed_in` now asks per reduction (`choice_placed`). The reduction's key is `<delta id>#<total minutes cut>`; the question id is `placed_vs_recorded:<key>`.

- A saved `reduce` rule (game scope, then `*`) cuts as before and writes a journal line ("Took 1h off the store time placed for X, as you chose.").
- A saved `keep` rule, or a "Keep both" answer, leaves both. A one-off keep is stored in `placement_kept` under the key, so the same cuts are not asked again; if the recorded play changes, the key changes and Moth asks again.
- No rule: nothing changes and the question waits in Needs you. Stale questions (the recorded play went away) are withdrawn on every pass.
- A one-off "Take it off" answer recomputes the reductions and applies only the one with the matching key (`placement::reduce_forced`).

### Remembered choices: Remote Play vs the PlayStation gain (conversion 5)

`console_events::merge_remote_play` used to take the Remote Play minutes of a game off the PlayStation gain that covered them. PlayStation's figure is its own, so it now asks first (`choice_stream`). The key is `<gain basis>#<streamed minutes>`; the question id is `stream_vs_psn:<key>`.

- A saved `deduct` rule (game scope, then `*`) does what it did before (amend the gain, or remove it when nothing is left) and writes a journal line.
- A saved `keep` rule, or a "Keep both" answer, leaves the gain as PlayStation reported it. The one-off keep is stored in `stream_kept` under the key; a different streamed total is a new key and is asked again.
- No rule: nothing changes and the question waits in Needs you; stale questions are withdrawn on every pass.
- A one-off "Take it off" answer applies only the gain with the matching key (`merge_remote_play_forced`). The pass stays idempotent, so another device lands on the same minutes.

### Remembered choices: the idle or sleep gap (conversion 6)

A game left open while the computer slept or the person sat idle used to be cut where the play stopped, always. Whether the gap counts is the person's to say, so after such a session is saved the poller calls `choice_gap::after_end` (device-only kind, game scope then `*`, one question for both idle and sleep).

- A saved `count` rule extends the saved session to the moment Moth noticed (minutes grow by the gap) and writes a journal line. A saved `skip` rule does nothing.
- No rule: the session stays as cut (the safe default, nothing counted) and a question waits in Needs you with the game, the length of the gap and why ("idle" / "asleep"). The question id is `gap_counts:<appid>#<cut time>`, so a repeat poll does not duplicate it.
- A one-off "Count it as play" finds the saved session by game, start and cut time and extends it to the noticed time; if it was edited or removed in between, nothing changes.
- Sessions that ended another way (stopped, game exited, paused too long) and gaps under a minute ask nothing. A failure here is logged and never stops the poll.

### Remembered choices: a folder that fits several games (conversion 7)

A folder (no store id, so matched by name only) used to be linked to every copy of the game it was named like, such as the same title on Steam and GOG. `matcher::match_installs` now takes the saved answers (`settled`, by `ambiguity_key`: the folder's path, or its name when it has none) and returns the folders that fit several games and have no answer in `Matching.ambiguous` instead of linking them. An install a store reported by id, and a name that fits one game, match as before.

- `choice_folder::settled` reads a per-folder answer first (`folder_settled`, written by every answer, remembered or not), then a saved rule (`process:<folder>`, then `*`). The choice is `all` or one candidate's appid; a choice naming no candidate settles nothing.
- A folder still unsettled raises a question ("Which game is the folder X?", "All of them" plus one button per candidate); stale questions are withdrawn on each scan. The scan runs twice over the match (once to find the ambiguous folders, once with the answers), which is cheap because it is all in memory.
- An answer takes effect on the next scan (the 10-minute timer, a sync, or Scan now). Rule-driven links are not journaled because the scan repeats them every time.
- `FolderName` stays a this-device-only kind.

## Remembered choices: the PSN cap and first-seen (conversion 8)

`psn::plan` still cuts a gain to the time since the last sync plus an hour, and still records only the recent window of a title first seen with more hours than that window holds. That fold is shared and must give every device the same minutes, so the cap stays in it. What the cap leaves out is now reported as `psn::Cut` (`extra` minutes ending at `end`), carried in `PsnState.cuts` with the poll that found it.

The question is worded by `moth_core::choices::psn_cap_question(lang, …)`. Its context keeps `appid`, `extra_minutes` and `first_seen`, so `choice_questions::pending` words it again in the language chosen when Notifications reads it (`choice_cap::reworded`); a row raised by an older version, without those fields, is shown as it was stored. The other kinds still show their stored text.

`choice_cap::settle` runs from `console_events::reconcile`. For each cut it builds the basis `psn-extra:{account}:{appid}:{poll}` and decides: a one-off answer (`psn_cap_answers`), then the game rule, then the `*` rule. `count` adds the extra minutes as an auto `playstation` session with that basis and journals it; `skip` does nothing; no answer raises the question `psn_cap:{basis}` and adds nothing. A basis that already has a session (even a removed one) is never added again, so counting is idempotent across passes and devices. Questions about cuts the fold no longer reports are withdrawn.

## Remembered choices: a spreadsheet name that fits several games (conversion 9)

`plan_import` no longer picks the store-reporting copy when a row's name fits more than one game you own (distinct appids): the row goes to `ImportPlan.held` and nothing is written for it. `choice_csv` looks up a saved answer for the name key (one-off `csv_settled`, then the rule at `process:csv:<key>`, then `*`): an owned appid sends the row to that game, `skip` leaves it out, and an answer naming a game that is no longer a candidate is ignored. Unanswered names raise `csv_match:<key>` and are reported in the import's skipped list; the answer applies the next time the file is imported (re-imports replace hours, so nothing doubles). Rows naming one game only behave as before. The restore dialogs already ask through `restore_conflict` (conversion 2) and have no name matching of their own.

## Remembered choices: Year Add over recorded play (conversion 10)

`year_edit::add` looks for closed sessions of the same game (any source) that overlap the added span. With none, it writes the session as before. With some, it resolves a choice: the answer being applied, else the rule (game scope, then `*`): `whole` writes the session as typed, `gaps` writes one session per stretch `moth_core::year_edit::uncovered` finds free (stretches under a minute dropped), `none` writes nothing. With no choice the add fails with `choice_overlap::MESSAGE`; `year_session_edit_now` then raises `log_overlap:<game>#<start>#<end>` after the rolled-back transaction (so the question is kept). Answering runs the same add with the chosen way (`apply_with`), and the answer is journaled; it has no undo token of its own. The Library's "log a session" path is a different command and is not affected.

## Remembered choices: a launcher rescan over a program or folder you set (conversion 11)

`choice_launcher::sync` replaces the unconditional `set_exe_path` / `set_game_dir` in `register_discovered`. `launcher_wrote` records what a launcher last wrote per game and place (program or folder). If the stored value still equals that, the launcher moved its own install and is followed silently. If it differs, the value is the person's: Moth keeps it and raises a `launcher_overwrite` question ("Use the launcher's" / "Keep mine", offers per game and for every game). "Keep mine" is stored in `launcher_kept` so the same pair is not asked again; "Use the launcher's" writes now. A remembered rule decides without asking. Each rescan pass re-raises and withdraws stale questions with `withdraw_kind_not_in`. With no answer nothing changes.

## Remembered choices: turning Detect games on over a stopped game (conversion 12)

`choice_exit::detect_turned_on` replaces the silent `lift_exit_blocks` in `change_toggle`. When Detect games goes from off to on, a blocked game (stopped or removed by the person) that Moth did not start and that may still run is no longer recorded again by default: a remembered rule (game scope, then every game) decides, else an `exit_block` question ("Record it" / "Keep it stopped", with game and every-game offers) is raised and the block stays. Games Moth started itself and that still run stay blocked as before. The block still lifts on its own after `EXIT_SEEN_POLLS` polls without the game; the next toggle withdraws questions for games no longer blocked. No new table, so no merge rule.

## Remembered choices: another device changed a synced setting (conversion 13)

Deliberately a journal and not a question (Nenad's decision, 2026-10-30). A Set event carries no record of what its writer had already seen, so Moth cannot tell a concurrent change from an ordinary later one; asking would fire on every normal remote change. The newest-wins fold stays as it is and stays the same on every device. `choice_synced::note`, called from `set_events::apply_remote_in` when a remote value replaces a different one, writes "Another device changed weekly hours from 9 h to 14 h." to the journal (`SyncConflict`) for weekly hours and the synced switches. A value still at its default is not noted (nobody chose it). The journal entry's Undo writes the old value back as a newer Set (`set_events::put`), which then wins on every device. Real conflict questions would need causality (a seen-vector on Set events, a sync-format change) and remain an open idea.

## Remembered choices: what conversion 14 covers

Exactly one item from the audit's "low-risk leftovers" list, chosen because current behaviour silently drops data on conflict:

- **"Try another Proton" no longer drops the Proton that worked** when the game's saved launch setup changed meanwhile (`launch_setup::remember_proton`). `choice_proton::settle` (new kind `ProtonKeep`, this device only) keeps it when a saved rule says so, else raises a `proton_keep` question ("Keep it" / "Leave the setup as it is", offers for the game and every game). Keep saves the Proton and marks it remembered over the changed setup, leaving its other fields. No new table, so no merge rule.

Looked at and left alone, with the reason:

- *Twin Merge keeps the lower id*: the screen already says which session a merge keeps and the person presses it, so nothing is silent.
- *Play picks a copy with a launcher or an installed one* (`play.rs launch_copy`): a deterministic, visible pick, and a question would block starting a game.
- *Phone usage trimmed under a Moth timer* (`phone_usage.rs`): the trimmed part is the same play seen twice, not conflicting data.
- *Same-name copies combine into one game, Epic duplicate rows, Library total prefers store hours*, and the other four carried idea rows (CPU winner moving a live session, umu ending a recording, the GOG fallback reading another game's info file, a failed Remote Play open leaving a pick): each needs its own design, so they stay idea rows in `review/IMPROVEMENTS.md`.

## Round 32: stale questions

- *Exit-block question*: the poll's live-state save (`with_state_ending`) withdraws `exit_block:<appid>` once the block is gone, and answering Record on a block that already lifted says so instead of unblocking, so an old answer cannot undo a newer Stop and save.
- *Proton-keep question*: `launch_setup::restore`, the one write point of a saved launch setup, withdraws `proton_keep:<appid>`, so a question about an older setup is never answered against a newer one.

## Round 33: narrower proton-keep withdrawal

- `restore` withdraws `proton_keep:<appid>` only when the saved Proton changes or the row is deleted. A program or argument edit, or its Undo, leaves the question: `keep` merges the Proton into the current row at answer time, so answering later overwrites nothing. `settle` replaces a pending question, so a second try's Proton is the one offered.
- Answering Keep checks the Proton is still installed and saves nothing when it is gone (`apply_with` takes the installed list, so it is testable).
- A pending per-game question is not re-keyed when `merge.rs` merges a game alias; it stays an idea row in `review/IMPROVEMENTS.md`.
- *Launcher-overwrite question*: its id and context now carry the value the person had (`mine`), so a changed place gives a new question and `settle` withdraws the old one; Use the launcher's writes only while the place still holds `mine`.
- *Undo of Stop and save* (`restore_stopped`) withdraws the exit-block question for the game it unblocks, like the poll's save does.
- *Open*: `answer_choice_now` runs `apply` inside `db::write`, and `exit_block` / `several_running` apply take `live::LOCK`; the watcher takes them in the other order, so the two can stall each other up to the 10 s busy timeout. Fixing it means applying live changes after the answer's transaction, which trades away atomicity of answer and apply, so it is asked of Nenad (`review/IMPROVEMENTS.md`).

## Round 34: live lock first when answering a choice

`answer_choice_now` runs inside `live::locked`, which takes `live::LOCK` before the database write, the watcher's order. `with_state` and `with_state_ending` inside it see a thread-local flag and reuse the held lock instead of waiting on it, so answering and applying stay one transaction. The flag is reset by a drop guard, so a panic cannot leave the thread skipping the lock. `choice_*.rs` and moth-core `choices.rs` are now part of the `ipc` slice.

## Round 34: stale questions at merge, PlayStation and several-running

- `merge_pair` withdraws every pending choice question whose context names the merged-away alias, so an old answer cannot write under it. Re-keying `game:<alias>` rules and the other device's local tables stay open (`review/IMPROVEMENTS.md`).
- The PlayStation account question is withdrawn by any successful connect and by a disconnect, so an old "different account" answer cannot wipe history later.
- A saved PlayStation answer and a saved Record answer for an exit block now leave a line in "Decided for you".
- The several-running answer says so when something else is already being counted instead of claiming it started the chosen game.

## Round 34 follow-up: a game link arriving folds the local tables

A game identity link that arrives from another device used to change only `game_identity`, so the alias stayed a live game here: its `exe_paths`, `game_dirs`, `launch_configs`, live-state block, pending questions and `game:` rules kept pointing at it. Nenad chose to re-key the local tables on arrival.

`merge::fold_local(conn, alias, canonical)` is the local, non-synced half of `merge_pair`, split out so both share it. `set_events::apply_identities` calls it after each applied link. It folds the local-only tables, withdraws questions naming the alias, re-keys `game:` and `pair:` rules to the canonical game (`moth_core::choices::rekey_scope`; a pair that becomes `x|x` is dropped, and the canonical's own rule wins a clash), and re-keys the live state (session, blocks, started list) with `merge::rekey_live`. It is idempotent: a second run finds nothing to move. Sessions are not touched, they arrive through the event log.

`merge_all` and `apply_remote` / `retry_unapplied` now run inside `live::locked`, so the live lock comes before the database write, as in `answer_choice_now`.

## Round 35: sync takes the live lock first

`device_sync` now takes `live::locked` before the outer `db::write` where it calls `apply_remote` and `retry_unapplied` (taking a chunk, releasing held changes, starting a pass); the locks inside `set_events` then only reuse it. Taking it inside the write transaction put the live lock after the database, the inverse of the watcher.

An arriving game link folds the non-synced tables (`fold_tables`) only for `local:` aliases. A link made with "Same game as" joins copies that keep their own owned and installed rows, so folding those on other devices would disagree with the linking device; the distinction between a merged duplicate and a linked copy is an open question in the log. Withdrawing questions (now also by the offers in the question text), re-keying rules (scope and a choice that names the alias) and renaming the exit block run for every link. `apply_remote_in` reads the recorded rows after the links are applied so the re-key is not written back over.

A restore question stores the length that was here when it was asked; answering "Use the backup's" skips sessions edited since.

## Round 36: the merge flag, clashes reported, settled choices re-keyed

A link carries a sibling log key `identity_merge:<alias>` (`true` for a merged duplicate, `false` for "Same game as"; cleared with the link). `merge::record_identity` writes `true`, `put_identity` writes `false`. Other devices fold an arriving link (`merge::fold_local`: tables, questions, rules, settled choices, exit block) only when the flag is true; a link with no flag, from an older build, keeps the old rule that only `local:` aliases are merges. A flag that arrives in a later chunk than its link is not re-applied: the link was already treated by the old rule.

When the alias and the main game both hold a rule, or an `exe_paths`, `launch_configs` or `game_dirs` row, that differ, the main game wins and a journal line names the dropped value. Its Undo (`SyncConflict`) puts the dropped value back (`choice_synced::undo`, which now also restores a local-table row). Same-valued rows stay silent.

`folder_settled` and `csv_settled` choices equal to the alias move to the main game; `withdraw_about` also matches an option id. `fold_local` and `withdraw_about` ignore an empty alias or main id. The restore guard also checks the session's start and appid. `choice_exit::detect_turned_on` runs under `live::locked` so reading and unblocking the list is one step.

## Round 37 follow-up

Round 37 follow-up: a game link keeps its self-link (`a -> a`) in the plan, the table and `flatten_identities`, because `group_copies` puts a copy with no link in a `name:` group and a copy linked to it in an `id:` group; dropping the self-link split a linked pair on the next pass. `put_identity` keeps the merge flag a link already has (a new link gets `false`). Folding a link adds the exit block for the main game but keeps the alias's, because the launcher's in-memory list still names the alias and an unblocked alias would start a new session; the alias's block lifts by itself. The Undo of a launch-setup clash withdraws the Proton question like `launch_setup::restore`. The restore question no longer stores the appid (any appid in a question's context makes `withdraw_about` delete the whole question on a merge); the guard checks start, end and length.

Round 38: the plan checks for loops only after the log's replacements are in (`plan_identity_apply` drops links the log lacks and seeds the log's self-links first), so swapping which copy is the main one is not seen as a loop whatever the key order. A launcher that finds a game whose only link is to itself registers it (`sync_discovered_games` treats only a link to another game as a merged alias). The person's own "Same game as" / "Not the same game" writes the flag `false`; restores and re-points keep the flag the link has.

Round 39 (Nenad's answers to the round 38 asks): a self-link now means only "Not the same game". `group_copies` makes any copy that another copy's link points at its own group root, with or without a link of its own, so `link_rows` no longer writes the main game's self-link and old data with or without it reads the same. When a link folds two games, `LiveState::rekey` (moth-core, pure) moves the live session, its process key, the idle block, the focus streak and the exit block from the alias to the main game, and `launcher::rekey_started` does the same for `STARTED` (not `STARTING`, whose claim removes the original string on drop), both under the live lock in `merge::rekey_live`; so a Stop is honoured and Play on the main game does not start a second copy. The one-time self-link repair was not built: a self-link now means "Not the same game", so writing one for every link target would contradict it, and grouping needs no write.

Round 39 follow-up: the reviewer showed that dropping the main copy's self-link let a new link leave an old one in place (the copy first by store order is not always the recorded root), which could form a loop or chain that `group_copies` splits. `library_identity::link_root` now reads the root the other game's links already name (followed to the end) and `link_rows` points every copy at it, so a new link always joins the existing root. Earlier README lines that say a game link keeps its main game's self-link describe rounds 37 and 38; since round 39 the self-link is only "Not the same game" (`flatten_identities` and the plan still keep one that exists). A copy that is only linked to still leaves a same-name copy with no link in its own `name:` group; that is the split round 38 asked about and Nenad chose to accept.

Round 40: `same_game::link_rows` now takes the recorded links (`repo::load_identities`) and joins the other game's recorded root (`same_game::identity_root`, pure, loop-safe, no hop cap), and also re-points the starting game's own root when this device does not own it, so a copy owned only on another device is not left behind; a read error now stops the link instead of reading as "no link". `world::build_groups` resolves each copy's identity to its root before `group_copies`, so a chain left by a restore or an undo (`x -> R -> Q`) still shows as one game. `link_root` is gone. Not changed: splitting off a root that another device's copy points at, and two devices linking the same pair from opposite sides offline (both devices record a null); both need a rule for which side wins and are `ask` rows.

Round 41 (Nenad's answers to the round 40 asks): when two devices link the same pair from opposite sides offline, the newer link wins on every device. `sets::plan_identity_apply` takes the link stamps (the hybrid clock and event id of each `identity:` log row; an unstamped row counts as oldest), applies newest first and refuses the older link that would close a loop, so every device ends with one group. `set_events::apply_identities` journals each refused link that the table still held ("Link dropped: a newer link on another device won") with an Undo (`{"identity":{...}}` payload) that puts the dropped link back as a fresh, winning link. Splitting off a group's root copy (`same_game::unlink_rows(members, appid, pointing)`) takes only that copy: the copies on other devices whose links named it (`library_identity::unlink_change` reads them from `repo::load_identities`, leaving out merged aliases via `set_events::merged_aliases`) are re-pointed to the first remaining copy. Still a note: Undo writes the earlier absolute rows even if another device changed them since, and does not capture the merge flag.

Round 41 follow-up: `same_game::unlink_rows(members, appid, links, merged)` now keeps the rest of the group on the recorded root when that root is not the split copy (a root owned only on another device is no longer cut off); only when the split copy is the root do the rest gather on their first copy and the far copies that named it follow them. `set_events::merged_aliases` uses the same rule as the arrival fold (the flag, else a `local:` id), so an old-format merge is skipped too; `is_merged` is the one place for it. The Undo of a dropped link now also clears the winning opposite row (so the table never holds the pair as a loop) and restores the dropped link's merge flag from the payload. The journal entry names the recorded (refused) link, only when the table still held it, and a journal error is logged and skipped instead of failing the chunk. A merged alias of a copy that stays leaves with a split root, because flattening points every alias straight at the root; that follows the "skip merged aliases" rule and stays a note.

Round 42: the Undo of a dropped merge link now folds the alias's local rows into the main game on the device that undoes it (`merge::fold_local`, as an arriving merge link does elsewhere), and `undo_decided_now` takes `live::locked` before the write so the live re-key keeps the lock order. Notes: an old journal entry without a `merged` key restores a plain link; the Undo clears only the direct opposite row, so a longer loop heals on the next pass with a second entry; flattened links are re-recorded with fresh stamps, so "newer wins" can pick an automatically flattened link over a person's newer one (grouping is unaffected, only the root and fold direction); the same drop can be journaled on several devices (Undo is idempotent), and none when the table held a flattened form.

Round 45, fix 2: the Undo of a dropped merge link folds the alias's synced rows too (`merge::fold_restored`, the same fold with `only_local = false`, so `merge_synced` rewrites them through the log); an arriving merge link still uses `fold_local` because the merging device already logged its synced rows. The undo test now runs through `choice_commands::undo_decided_in` (the production path of `undo_decided_now`) and checks that a `prefs_completed` row under the alias moves to the main game.
  A merge also rewrites the `account|appid` text of `lost_play.chosen` and of a remembered `LostPlayCopy` rule from the alias to the main game (`merge::rekey_lost_play_choices`, `rekey_copy_choice`), so the person is not asked again (audit A15). The registry already covered `proton_keep`, `exit_block`, the `game:`/`pair:` rules and the alias `local_games` row; Undo payloads are not re-keyed by a later merge (still open).
  Flattening a link chain (`merge::flatten_identities`) re-points the link with `set_events::put_identity_flattened`: the new fact keeps the old link's wall time and device and takes the next counter (`session_events::emit_keeping_stamp`), so a flatten is never newer than a person's later link (audit A14). `record_identity`'s re-point of the aliases of a merged game still writes a fresh stamp, because it is part of the person's own merge.

Round 45, fix 3: linking or splitting a group no longer writes merge flag `false` onto merged aliases that still have their own card: `library_identity::write` keeps the held flag and only a self-link ("Not the same game") sets `false`. `IdentityBefore` now holds the flag as well as the canonical, and Undo puts both back through `put_identity_as`. The test splits a root while a flagged alias is re-pointed and checks the flag after the split and after Undo.

Round 45, fix 4: `session_twins` compares the identity root of each session's game (`by_game`, over `repo::load_identities`), so same-start sessions on two linked copies count as the same game: they get Merge instead of Remove and `merge_identical` picks them up. The names and rows on screen still use the session's own copy. The test links `gog:9` to `730` and checks the group, then `merge_identical`.

Round 45, fix 5: a focus takeover by a game Moth started (`obs.launched`) is recorded as `Launched`, not `Detected` (`LiveState::mark_launched`, called after a replacement in `tick`), so the CPU tie-break guard of `launched_session_runs` applies to it. A takeover by a game Moth did not start stays `Detected`.

Round 45, fix 6: `proton_run::game_in_use` also counts a live session that follows the game's process (`followed()`), so "Start fresh" cannot pass for a swapped session still running after a Moth restart.

Round 45, fix 7: the library commands that name a game (Up next, move to front, release alert, pin, due, hide, show again, bulk actions, adding a wishlist game) refuse an appid that is not a card, as `library_set_status` already did, so a webview call cannot leave rows in prefs for a game that does not exist. The five inline commands became `*_change` functions beside `hide_change`, so the test calls the code the commands run.

## Lost play (round 46)

A session the watcher lost (it began while the watcher was down, or was seen for under a minute), and whose game closed before the watcher came
back, used to end at 0 s and vanish. `live::recover_after_crash_with` now keeps a mark of it in the
`lost_play` table (schema v10, local to this device: it is not in the event log, and a game merge only re-keys its appid): the game, the start and the moment Moth noticed.
Only a followed process counts, only when Moth noticed it a minute or more after the start, and only a run that was not kept (under a minute of play seen, or none).

- Stores that report lifetime play time (Steam, Xbox): the mark waits (`waiting`). When the next
  sync shows extra hours for a copy of that game whose interval holds the start day,
  `moth_core::lost_play::prefill` puts the first suggested day at the lost start, as long as the
  hours allow and the session could have run (never past the noticing, never in the future). Hours
  beyond that are spread by the normal rules on other days. The answer is still a question.
- A delta of zero or less, or one for a different interval, never uses the mark.
- More than one copy could supply the hours: Moth asks `ChoiceKind::LostPlayCopy` ("remember this
  choice" applies) and guesses nothing. The answer is stored in `lost_play.chosen`.
- GOG, Epic and local games: a plain notice only, with the hint to add the time by hand.
- After 7 days with no hours the mark expires into a notice, which goes after another 7 days. A
  mark whose hours were placed (a `store-hours` session at the same start) is deleted.
- Notices travel in `PlacementView.notes` and show as Needs-you items without actions.

The remembered `LostPlayCopy` rule is kept for this device only (`this_device_only`, scope
`device:<id>|game:<root>`), like the marks it serves: which copy ran is a fact about one computer.
A rule that arrives from another device, or an older unprefixed one, carries a different scope, so
`choice_rules::resolve` never matches it. It still shows in Settings > Remembered choices, and this
device's own and shared rules have "Ask me again", and another device's rule has "Hide here"
(`RuleRow.hide_only`):
- This device's own rule, and a shared one, are forgotten: a synced delete.
- Another device's rule is only hidden on this device (`choice_rules::forget_here`, `hidden_rules`
  table, schema v11: kind, scope and the choice that was hidden; local to this device, not in the log,
  so Delete all removes it with the database file, the JSON full backup leaves it out and the merge registry needs no entry as
  it has no appid column). "Ask me again" writes no delete event, so it can never remove a device's live rule (a game
  merge's re-key still rewrites rule keys, and is a separate path). `choice_rules::visible` drops a hidden row only while its choice is unchanged: if the
  other device later changes the rule it shows again. Hiding is display only; `resolve` is untouched.
  After a game merge re-keys a rule's scope the old hidden row no longer matches, so the re-keyed rule
  shows again.
- The row names its device: a paired or known device by name ("on Steam Deck"), an id this install
  once used (`sync_peers::former_ids`, after a copied data folder switched ids) as "on a copy that kept
  this install's old id", any other as "on a device that is no longer paired". "Forget this device" is
  not a revoke, and a retired or reinstalled device stays in `peer_ids` until it is forgotten, so
  "no longer paired" can still be a device that is alive and syncing: that is why nothing is ever
  deleted for it.
- This holds for every device-only kind. Names come from `sync_peers::peer_names`, looked up only when
  such a rule exists.

Two tests were made collision-proof (unique appids per run, no shared `STARTED` entries):
`proton_run`'s swapped-session test and `session_twins`' linked-twins test.

Audit A16: when a game link makes two remembered rules clash (`merge::rekey_rules`), the journal note always names what was kept and dropped, but its Undo is attached only when the surviving rule is shared or belongs to this device. A rule scoped to another device (`device:<id>|…`) gets a note without an Undo, so this device never writes another device's rule (`a_clash_between_another_devices_rules_is_told_but_cannot_be_undone_from_here`).

Audit A35: a backup (`BackupDoc`, still format version 1; an older file reads with the new lists empty) now carries `dismissed_fills` (games whose "fill in hours" question was dismissed, `fill_hours_dismissed`) and `kept_sessions` (the start of every long session the person chose to keep, `session_checks`). A restore adds the ones this computer lacks: a dismissal only for a game it has, a kept session only when a session with that start exists after the sessions are restored (the answer is stored under the session's event id (falling back to its start)). They count in `library_items_restored`, and `UndoEntry::Dismissals` takes back exactly what the restore wrote. `removed_play` stays device-local (Nenad).

Audit A17: a merge's re-key of the launcher's `STARTED` list (`merge::rekey_live`) now runs after the outermost write has committed (`db::after_commit`, a per-thread queue `run_write` settles: run on the outer commit, dropped when that write or a nested savepoint rolls back). A rolled-back fold used to leave a game Moth started under the main game's id until the next pass. What stays open from the old notes: a Play or poll that resolved the alias just before the fold still finishes under the alias, and removing a dropped link does not re-key live state.

Round 91: answering Not play on a question whose placed answer was voided (its sessions deleted) removes the void placed row under that id, so a later extra cannot bring it back. A restored kept long session is stored under its session's event id like a live keep, so editing its start later keeps the answer. The `db::after_commit` queue is cleared when an outermost write begins, so a panic that skipped the settle cannot leak a queued re-key into a later commit. The A32 restore of a reduced PlayStation gain was taken back: it flipped gains between devices with different views of a stream. Not play's Undo puts the voided placed row back too (round 92). A restored keep covers one session per start; two sessions sharing a start keep only the first, a known note. Round 94: placing an answer drops the voided placed rows (sessions all gone) of the same game whose interval covers one of its days, and its Undo puts them back, so a void answer's stale days cannot be revived by the next answer's session on a day two intervals share. An answer is still kept alive by any placed session of the game inside its interval; telling two live neighbours' sessions apart on the shared day needs the answer to own its sessions' event ids (a planned schema step, asked in the morning list). The A16 sentence "never writes another device's rule" means it withholds the Undo: `rekey_rules` still moves rules scoped to other devices. Round 96: `apply_remote_in` folds a merge-flagged link's alias into its main game after the recorded set rows have been applied to the tables, not before, so `rekey_rules` builds its edits from rows that match the log and cannot write a stale rule over another device's later change to it or bring a forgotten one back. Round 99: `reseal_own` seals an own chunk whose events were all compacted away as an empty chunk, so the hole is repaired like `seal_holes` does; clearing a game link through its table also forgets its `identity_merge:<appid>` flag, so a later plain link does not inherit it.

### Run marker and takeover (round 105)

`problems::end` runs before `single_instance::release` on exit, so a relaunching (takeover) instance never reads the old run's live marker or has its own marker deleted by the old one. `end()` sets `ENDED` under the write lock; the run heartbeat exits on that flag, not on a missing file, so Delete all removing `run.json` does not end crash detection for the run (the next heartbeat writes the marker again).

### UX review fixes (2026-11-03)

- Experimental connectors say "Pause syncing" / "Resume syncing" (was Turn off / Turn on) and the state reads "Syncing paused" (`settings_view::TURNED_OFF`, `connector_state`).
- `KeyField.saved` (from `StoreIn.key_saved`, set for Steam from `steam_setup::steam_key`) lets the key field show "Saved" instead of an empty input; the key itself never leaves the keyring.
- `DevicesStatus.ok` is true only with at least one other device and none stale or clock-skewed; the UI shows its check from it.
- The long-session inbox's "Fix in Year" opens the Year screen's Time tab (was Tonight).
- The Collection people note says "on new games / on the backlog / on old friends".

### Pad session logging and HLTB zeros (round 109)

The pad's Log missed time forms (`LogDialogTv`, the TV box in `FixHoursBox`) have no start-time field, so they send `ends_now: true`; `library_log_session` then moves a session that would end after now back to end at now (`ending_by`, same length). The desktop form keeps its start field and still refuses a future end. HowLongToBeat returns `comp_main: 0` for multiplayer titles; a zero time is no time, both when parsed (`hltb.rs`) and when read (`game_rows.rs`), so such a game is not "Under 5h" and draws no zero-length bar mark.

## Phone app icons as cover art

Games played on the phone (`phone_games` rows: Android package to appid) often have no store art: `local:` games have no connector, and the SteamGridDB key lives only on the PC. `phone_art::fill_icons` gives each such game the installed app's launcher icon as its cover. The plugin command `appIcon` (`MothPlugin.kt`) loads `PackageManager.getApplicationIcon`, draws it (adaptive icons included) rounded and centred on a dark 600x900 tile, the shape of the portrait slot, so `object-fit` never stretches or crops a square icon; Rust only stores the PNG. Nothing in the frontend changed: the file is `{key}_icon.png`, a new `ArtKind::Icon` that sits last in `BY_PRIORITY`, so the existing cover map and `art://` URLs pick it up.

- **Never over real art.** An icon is written only when the game has no art file of any other kind (custom, portrait, cover, SteamGridDB, lutris, wide). When real art appears the icon file is deleted on the next pass. The fetch planner ignores icons, so real covers are still fetched for these games.
- **Steam/GOG ids wait.** The cover map falls back to the Steam CDN for a Steam id with no file, and an icon file would hide that. So an id with a store address gets an icon only after the store fetch left its miss marker.
- **Idempotent.** A game that already has an icon is skipped without asking the phone. One icon per game even with two packages.
- **When.** After each usage round (`phone_games::round`) and at the end of every cover fill (`covers::fill_once`, which runs after sync passes), through `phone_games::refresh_icons`; it emits `COVERS_CHANGED` when something changed. Off Android it does nothing.
- **Not covered.** Apps in "Found on this phone" that are not yet added have no appid, so no art slot; they get an icon once added. Unverified without a device: the Kotlin rendering and the plugin round trip.

## Covers sent to the phone over LAN sync (`cover_sync.rs`, `lan_covers.rs`)

The phone has no SteamGridDB key and cannot fetch `local:`, GOG or Epic art, so after an event pass it asks a paired PC for the covers it lacks. The art cache itself is not synced (SYNC_SPEC says store caches stay local); only these small copies travel.

- **Transport.** A second connection to the same peer on TCP 47210, after the event pass, never inside it. The listener tells it apart by the first frame: `{"op":"covers","proto":1,"device","nonce","want":[key,...]}`. That frame is sealed under the sync key exactly like the hello (same challenge, client nonce bound after it), so an unpaired device, or one with another key, never gets an answer. A device on the forgotten list gets an empty answer. The reply starts with a small `{"op":"ready"}` frame, because the asking side caps the first frame it reads at the hello size (64 KiB) until one frame has opened under the key, and a cover can be larger; then one frame per file, `{"op":"cover","key","kind"}` with the image as the blob, then `{"op":"end","missing":[key,...]}`. The event protocol and its version number are untouched; an older listener does not know `op` and refuses the hello, which the phone only logs.
- **Who asks.** Only Android (`lan_covers::ASKS_FOR_COVERS`), from the 60 s `lan_peers` loop through `lan_sync::cover_step`, after `sync_peers` finished, honouring the keychain pause (the loop already skips then) and the cancel flag. The PC never asks. A phone asks only the peers it dials (`install.sync_peers`); a phone that only listens is not served. `sync_now` does not run the cover step; the next loop does. No metered or low-battery setting exists in the app, so none is checked.
- **What is asked.** `cover_sync::wanted`: keys (`sanitize_art_key` of the appid) of library games with no art file except an icon, `local:`/epic games before store ones, at most 200, minus keys a peer said it lacks in the last six hours (in memory, cleared on restart). Nothing is asked when the list is empty, so a phone with full art opens no connection.
- **What the PC sends.** For each asked key, in order, the winning real picture (never an icon), re-encoded: decoded (PNG or JPEG; WebP files are skipped), scaled down to fit 400x600 (never up), flattened to RGB and written as JPEG at quality 82 down to 32, then shrunk by a quarter per round, until it is at most 120 KiB. A picture the person chose on the PC (`custom`) travels as `portrait`, so it never arrives as a phone-reserved custom pick. At most 60 files and 8 MiB per request; the phone asks again on the next loop for the rest. 600 covers come to well under 40 MB.
- **Each cover as it is made (Nenad, 2026-11-25).** The PC sends `ready` at once and each cover as soon as it is re-encoded (`cover_sync::answer_each`), then `end`. It used to re-encode every asked picture (up to 60, each possibly a large PNG through Lanczos) before its first frame, while the phone waits 15 s per frame, so a slow PC with many big pictures timed out every pass with nothing stored (sync round 161). Now each frame comes one re-encode after the last, and the phone stores each cover as it arrives, so even a pass cut short keeps what came. The PC starts new pictures only for 30 s per request (`SEND_WITHIN`, inside the phone's 45 s), then sends `end`; keys it did not reach are not in `missing`, so the phone does not back off from them and asks for them on the next loop. The frames and their order are the ones the phone already accepted, so an older phone needs nothing new. A single picture that takes over 15 s to re-encode still times the phone out.
- **PC checks.** A key must be letters, digits, `_` and `-` only, at most 80 bytes (`strict_key`: no dot, separator or drive), otherwise it is ignored. File names come from a scan of the art folder, never from the request; a symlink or a file over 32 MiB is not read.
- **Phone checks (`cover_sync::receive`).** Key strict and among those it asked; kind from the closed list portrait, cover, sgdb, lutris, wide (not `custom`, not `icon`); at most 120 KiB; PNG or JPEG magic; a real decode within 8000 px and 320 MiB; stored dimensions 16..1000 wide and 16..1500 tall; refused when the game already has any art other than an icon, so a chosen cover and fetched art are never overwritten. The file is written by the existing atomic `store_kind` (temp, then rename) under a name built from key and kind; no `.miss` marker is ever stored; the stale `{key}_icon.png` is removed. A request is cut off after 60 files or 8 MiB, an unknown `op` ends it, and the whole exchange has 45 s (15 s per step), so a stalled peer costs at most one loop turn. The phone emits `COVERS_CHANGED` when something was stored; the frontend is unchanged because the files are ordinary art files.
- **Limits.** Real art that changes later on the PC does not replace a copy the phone already holds. Unverified without a device: the Android build running the loop, a phone dialling a real PC.
- **Tests.** `cover_sync` (key and kind lists, re-encoding and the size cap, noise shrunk to fit, symlink, file cap, store and icon replacement, a table of adversarial files: traversal and absolute keys, custom/icon/unknown kind, unasked key, oversized, non-image, truncated PNG, bad dimensions, existing art) and `lan_covers` (a full localhost request and reply between a PC and a phone art folder, a wrong key, a forgotten device, a server with no art folder, a hostile peer sending traversal keys, executables and unasked files, a flood past the cap, an unknown message).

## Covers sent to the phone over LAN sync (`cover_sync.rs`, `lan_covers.rs`)

The phone has no SteamGridDB key and cannot fetch `local:`, GOG or Epic art, so after an event pass it asks a paired PC for the covers it lacks. The art cache itself is not synced (SYNC_SPEC says store caches stay local); only these small copies travel.

- **Transport.** A second connection to the same peer on TCP 47210, after the event pass, never inside it. The listener tells it apart by the first frame: `{"op":"covers","proto":1,"device","nonce","want":[key,...]}`. That frame is sealed under the sync key exactly like the hello (same challenge, client nonce bound after it), so an unpaired device, or one with another key, never gets an answer. A device on the forgotten list gets an empty answer. The reply starts with a small `{"op":"ready"}` frame, because the asking side caps the first frame it reads at the hello size (64 KiB) until one frame has opened under the key, and a cover can be larger; then one frame per file, `{"op":"cover","key","kind"}` with the image as the blob, then `{"op":"end","missing":[key,...]}`. The event protocol and its version number are untouched; an older listener does not know `op` and refuses the hello, which the phone only logs.
- **Who asks.** Only Android (`lan_covers::ASKS_FOR_COVERS`), from the 60 s `lan_peers` loop through `lan_sync::cover_step`, after `sync_peers` finished, honouring the keychain pause (the loop already skips then) and the cancel flag. The PC never asks. A phone asks only the peers it dials (`install.sync_peers`); a phone that only listens is not served. `sync_now` does not run the cover step; the next loop does. No metered or low-battery setting exists in the app, so none is checked.
- **What is asked.** `cover_sync::wanted`: keys (`sanitize_art_key` of the appid) of library games with no art file except an icon, `local:`/epic games before store ones, at most 200, minus keys a peer said it lacks in the last six hours (in memory, cleared on restart). Nothing is asked when the list is empty, so a phone with full art opens no connection.
- **What the PC sends.** For each asked key, in order, the winning real picture (never an icon), re-encoded: decoded (PNG or JPEG; WebP files are skipped), scaled down to fit 400x600 (never up), flattened to RGB and written as JPEG at quality 82 down to 32, then shrunk by a quarter per round, until it is at most 120 KiB. A picture the person chose on the PC (`custom`) travels as `portrait`, so it never arrives as a phone-reserved custom pick. At most 60 files and 8 MiB per request; the phone asks again on the next loop for the rest. 600 covers come to well under 40 MB.
- **Each cover as it is made (Nenad, 2026-11-25).** The PC sends `ready` at once and each cover as soon as it is re-encoded (`cover_sync::answer_each`), then `end`. It used to re-encode every asked picture (up to 60, each possibly a large PNG through Lanczos) before its first frame, while the phone waits 15 s per frame, so a slow PC with many big pictures timed out every pass with nothing stored (sync round 161). Now each frame comes one re-encode after the last, and the phone stores each cover as it arrives, so even a pass cut short keeps what came. The PC starts new pictures only for 30 s per request (`SEND_WITHIN`, inside the phone's 45 s), then sends `end`; keys it did not reach are not in `missing`, so the phone does not back off from them and asks for them on the next loop. The frames and their order are the ones the phone already accepted, so an older phone needs nothing new. A single picture that takes over 15 s to re-encode still times the phone out.
- **PC checks.** A key must be letters, digits, `_` and `-` only, at most 80 bytes (`strict_key`: no dot, separator or drive), otherwise it is ignored. File names come from a scan of the art folder, never from the request; a symlink or a file over 32 MiB is not read.
- **Phone checks (`cover_sync::receive`).** Key strict and among those it asked; kind from the closed list portrait, cover, sgdb, lutris, wide (not `custom`, not `icon`); at most 120 KiB; PNG or JPEG magic; a real decode within 8000 px and 320 MiB; stored dimensions 16..1000 wide and 16..1500 tall; refused when the game already has any art other than an icon, so a chosen cover and fetched art are never overwritten. The file is written by the existing atomic `store_kind` (temp, then rename) under a name built from key and kind; no `.miss` marker is ever stored; the stale `{key}_icon.png` is removed. A request is cut off after 60 files or 8 MiB, an unknown `op` ends it, and the whole exchange has 45 s (15 s per step), so a stalled peer costs at most one loop turn. The phone emits `COVERS_CHANGED` when something was stored; the frontend is unchanged because the files are ordinary art files.
- **Limits.** Real art that changes later on the PC does not replace a copy the phone already holds. Unverified without a device: the Android build running the loop, a phone dialling a real PC.
- **Tests.** `cover_sync` (key and kind lists, re-encoding and the size cap, noise shrunk to fit, symlink, file cap, store and icon replacement, a table of adversarial files: traversal and absolute keys, custom/icon/unknown kind, unasked key, oversized, non-image, truncated PNG, bad dimensions, existing art) and `lan_covers` (a full localhost request and reply between a PC and a phone art folder, a wrong key, a forgotten device, a server with no art folder, a hostile peer sending traversal keys, executables and unasked files, a flood past the cap, an unknown message).

## Saved views

- **What.** A named Library filter set plus sort and grid/list mode (`moth-core/src/saved_views.rs`). One row per view in `saved_views (uuid, id, body)`; `body` is JSON (`name`, `sort`, `mode`, `filters`, `position`). It is a synced prefs table like shelves (`prefs_rows`, `set_events`, `merge::SYNCED`), so devices share views and the person's order (`position`). It has no `appid`, so it has no `merge::RULES` entry.
- **Commands** (`commands/saved_views.rs`): `get_saved_views`, `save_view`, `update_view`, `rename_view`, `delete_view`, `order_views`. Each change returns `{view, toast, undo}`, checks the wipe guard and is undoable through `UndoEntry::Prefs`. Ids are UUIDs made here.
- **Rules.** Names are trimmed, 1 to 60 characters, no control characters, unique ignoring letter case; at most 40 views. A view naming a deleted shelf shows without that shelf. A body that cannot be read is skipped. Delete says "Deleted {name}. Your games are untouched."
- **Copy.** All words come from Rust (`SavedViewsView`): the "Keeps your {n} filters and the sort" note comes as three templates (`keeps_many` with `{n}`, `keeps_one`, `keeps_none`); each view carries `filter_count` and `update_label`.
- **Backup.** `prefs_merge` cleans incoming views like other synced maps.

## DLC release dates (2026-11-08)

`fetch/appdetails.rs` keeps the `dlc` appid list Steam gives in each game's `appdetails` (in `genres.json`; entries cached before that are asked again once a day). `dlc_releases.rs` then looks up every listed DLC the user neither owns nor wishlisted and writes `dlc_releases.json` (`{dlc appid: {parent, name, date, coming_soon, fetched_at, settled}}`), after the appdetails pass in `sync.rs`. Most-played parents go first, and the limit, per-appid failure back-off (`appdetails_failures.json`) and 429 pause are shared with the appdetails pass. A DLC already out, or one Steam gives no date for (`settled`), is never asked again; an upcoming date is asked daily. `tonight.rs` feeds the dated ones to the Release radar (`TonightInput.dlc`).

## Release dates from every store (2026-11-19, `src/release_check.rs`, `moth-core/src/release_check.rs`)

Steam's appdetails pass (`fetch::fetch_appdetails_cache`) only asks about Steam appids, so a GOG, Epic or hand-added (`local:`) wishlist item or DLC never had a release date, and a goal could not wait for it. `release_check.rs` fills that gap, as a step of a full, GOG or Epic sync (`sync.rs`, `release_dates_elsewhere`, before the appdetails pass), for every wishlist item whose appid is not a Steam one.

- **Once a day per item** while its release is ahead, not a calendar date yet, or still "coming soon"; one that is out is never asked again (`moth_core::release_check::due`, which Steam's pass now uses too). The sync's lookup limit, the per-item failure wait (1, 2, 4, then 7 days in `appdetails_failures.json`) and the spacing between requests are shared with the appdetails pass.
- **Its own store first.** For a `gog:` id: `GET https://api.gog.com/products/<id>` (public, no sign-in, the host the wishlist import already calls). `release_date` is an ISO date or `null` (`game_type` `dlc` marks a DLC). The catalog search was not used: it needs the title and a match, where the product id is exact.
- **Then the same game on Steam,** when the own store gave no calendar day (GOG with `null`, every Epic and `local:` id): `GET https://store.steampowered.com/api/storesearch/?term=<name>&l=english&cc=US`, taking only the one result whose name equals the item's once both are normalised (`lutris_match::normalise`: case, punctuation and articles go, every other word stays; two different apps with that name is no match), then `appdetails` for that appid (`release_date`, `type`, `fullgame`). The matched appid is kept (`steam_appid`), so later days skip the search. Epic's own store API is not used.
- **What is kept** in `release_dates.json`, beside Steam's own entries and in Steam's date text ("Mar 12, 2027"), so the card, the radar, release alerts, goal links and `finish_release::follow` read it unchanged: `{date, coming_soon, fetched_at, source: "gog"|"steam", steam_appid?, base?: {appid, name}, dlc?}`. Neither store having a date is stored as "no date yet" (`date` is Steam's text such as "Coming soon", else empty; `coming_soon` true). A request that failed writes nothing, and an answer with less than before never wipes a calendar date still ahead (`release_check::entry_after`). Steam's own pass now also keeps `base` (from `fullgame`) and `dlc` for a wishlisted Steam DLC.
- **Example.** "The Witcher 3: Wild Hunt — Songs of the Past" (`gog:1179418179`, added by hand): GOG says `release_date: null`; Steam's same-named DLC is 5006530, "Coming soon", `fullgame` 292030. Stored: `{"date": "Coming soon", "coming_soon": true, "steam_appid": "5006530", "base": {"appid": "292030", ...}, "dlc": true}`.
- **Safety.** https only (a test may use a local stub), a 15 s timeout and a 2 MB cap on every answer, redirects never followed, Moth's user agent. A 429 ends the run and leaves that store alone for its `Retry-After` (an hour by default; Steam's pause is the shared `paused_until`, GOG's is `gog_paused_until`). Nothing at all while Moth's manifest pauses `release_dates` (`updates::remote_off`). No new data file: everything goes into `release_dates.json` and `appdetails_failures.json`, both already in `delete_all`.
- **Not verified live:** the answers above are written from the endpoints' known shapes; the tests use a stub server.
- **For the goal picker** (target-first: pick the release, then the games to finish before it):
  `get_upcoming_releases` (`MothApi.getUpcomingReleases(): Promise<UpcomingRelease[]>`, built by
  `release_check::upcoming_releases` and `moth_core::release_check::upcoming`) lists every wishlist game or DLC not
  out yet plus the upcoming DLC Steam lists for owned games (`dlc_releases.json`, dated or "coming soon"), each once:
  `{appid, name, store, release_date: "YYYY-MM-DD" | null, dlc, base_appid, base_name, base_library_appid, on_wishlist}`,
  soonest first, undated last, then by name. The base game is Steam's `fullgame` (kept in `release_dates.json`) or the
  owned game a listed DLC belongs to; `base_library_appid` is that game in the library (same appid, or the same
  normalised name, so a GOG copy of a Steam-named base counts). The card's "Before a release" list now offers the same
  upcoming DLC of every owned game (not only this game's), undated ones included and last, with no appid twice.

## Game Pass leaving soon (G1, 2026-11-14, `src/game_pass.rs`, `moth-core/src/game_pass.rs`)

The card's note "Leaves Game Pass on 3 Nov. At your pace you'd finish after that." (`game_card::header::subscription_note`) now has a source. **Unofficial and unverified**: the two Microsoft endpoints are undocumented, public and need no account; they are what xbox.com's own Game Pass pages call and what several open-source projects use, but neither host was reachable from where this was built, so the answer shapes in `moth-core/testdata/game_pass_*.json` are written from those projects' parsers, not captured.

- **Lists.** `GET https://catalog.gamepass.com/sigls/v2?id=<list>&language=en-us&market=US` for the two "Leaving soon" collections: `cc7fc951-d00f-410e-9e02-5e4628e04163` (PC, `SubsXGPLeavingSoon` in xbox.com's catalogue script) and `393f05bf-e596-4ef6-9487-6d4fa0eab987` (console). The answer is an array: a header object (`siglId`, `title`), then `{"id": "<product id>"}` per product. An empty list is normal; more than 200 ids is refused.
- **Products.** `GET https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds=<ids>&market=US&languages=en-us`, 20 ids a request: `Products[].ProductId`, `LocalizedProperties[0].ProductTitle`, and per SKU `Availabilities[]`. The leaving date is the earliest `Conditions.EndDate` of an availability whose `Remediations` has an `Upsell` to a `CFQ7TTC0…` product (the Game Pass plans). Dates from year 9000 on mean "no end". Microsoft's end times fall early in the UTC morning after the announced day (16 Oct 09:59 UTC for games announced as leaving on 15 Oct), so the day is taken 12 hours earlier. This rule comes from one open-source project's live check on 2026-10-07; it is the part most likely to be wrong.
- **No end date.** A listed game without a usable end date (none, older than the read, or more than 120 days after it) leaves on Microsoft's next removal day: the 15th or the last day of the month, whichever comes first on or after the day the list was read (`game_pass::removal_day`). A list read on the 16th of a month that still shows a game that left on the 15th would give the end of the month; the end date avoids that when Microsoft publishes one.
- **Matching.** By name only: Moth keeps no Microsoft product id (OpenXBL's Xbox titles are `xbox:<titleId>`). A listed title loses its platform tail ("- Windows", "for Windows 10", "(PC)", "Xbox Series X|S", ...) and is compared with every copy name of the game by `same_guess::same_name` (equal words after dropping edition words, a tail of up to three words, or a near spelling of ten letters or more; a sequel number never matches). Only a game whose card copy is marked Game Pass (`prefs_ownership`) gets the note; the other copies' ownership doesn't count.
- **Fetch.** A step of a full sync (`sync.rs`, after the GamesDB tags), only while some copy is marked Game Pass and `updates::remote_off("gamepass")` hasn't paused it. At most once a day: `game_pass_leaving.json` keeps `{"list": {"listed_on", "titles": [{product_id, title, ends}]}, "failures": …}`. A failure (network, HTTP status, an answer of another shape, more than 8 MB) keeps the last list and waits 1, 2, 4, then 7 days (`fetch::note_failure`). One second between requests; Moth's usual user agent; US market and English titles.
- **Reading.** `library.rs` loads the file into `WorldParts.game_pass_leaving`; `world::card_game` fills `CardGame.leaves_on` through `game_pass::leaves_on` with today, and a day already past gives nothing.
- **PS Plus is left out.** Sony shows "Last chance to play" only on the PS5's PS Plus tab and in a PlayStation Store category served by its web store's GraphQL with persisted query hashes that change; no public, stable list was found. The `ps_plus` note stays without a date.

## Save backups through Ludusavi (G7, 2026-11-14, `src/save_backups.rs`, `moth-core/src/save_backup.rs`)

Moth keeps no save database. It uses [Ludusavi](https://github.com/mtkennerly/ludusavi) (MIT), an outside program the person installs, which knows where thousands of games keep their saves (the PCGamingWiki-based manifest). Moth downloads nothing; without Ludusavi nothing happens and Settings says so. Moth never restores or deletes saves: "Restore in Ludusavi" opens Ludusavi's own window.

- **Finding it** (`save_backups::locate`, places in `save_backup::places`): the program picked in Settings › Tracking › Save backups (kept only when `--version` answers `ludusavi <version>`), else `ludusavi`/`ludusavi.exe` on `PATH` (absolute entries only, `proton_run::find_program`, which also looks in `~/.local/bin`), else the usual places from Ludusavi's installation guide: `~/.cargo/bin`, then Flathub's per-user and system installs (`~/.local/share/flatpak/app/com.github.mtkennerly.ludusavi`, `/var/lib/flatpak/app/...`, started as `flatpak run com.github.mtkennerly.ludusavi`, needs `flatpak` on `PATH`); on Windows Winget's `%LOCALAPPDATA%\Microsoft\WinGet\Links\ludusavi.exe` (and its package folder), Scoop's shim and app folder, and `~\.cargo\bin`. A portable download elsewhere (the Downloads folder, a Steam Deck's home) is picked by hand: Moth doesn't run programs from Downloads on its own. Never on a phone. The picked path is kept in `save_backups.json` (device-local, like the switch).
- **The switch** "Back up saves after playing" (`backup_saves`, off out of the box, in `device_settings::DEVICE_TOGGLES`, so it never syncs; shown with the "This device only" chip) appears only when Ludusavi is found.
- **When.** The watcher, right after it saved an ended session (`watch/poll.rs`), calls `save_backups::after_session`. `save_backup::due_after_session` says yes only when the switch is on, Ludusavi is found, the game can have PC saves (not PlayStation, Switch, emulated or phone games), the session followed a process (Detected or Launched, not a timer) and ended because the game closed (`GameExited`: an idle stop, a sleep or a replaced session may leave the game open), the session was long enough to keep, no backup of that game is queued or running, and the last one is at least two minutes old. The backup then runs on its own thread; the watcher only read a switch, a JSON file and a few file names.
- **The run.** One Ludusavi at a time (they would share its config, cache and backup folder), each step with a limit after which the process is killed: `ludusavi --try-manifest-update find --api --backup --normalized [--steam-id <id> | --gog-id <id>] -- <name>` (120 s; a first run may download Ludusavi's manifest; `--try-manifest-update` lets it answer offline), then `ludusavi --try-manifest-update backup --api --force -- <title>` (600 s), then, when something was backed up, `ludusavi --no-manifest-update backups --api -- <title>` (30 s) for the game's backup folder. `find` takes the Steam id for Steam games and the GOG id for GOG games (Ludusavi tries the id, then the exact name, then the name without case, edition and year suffixes); Epic, itch.io, Xbox and local games go by name. `--` keeps a name that starts with `-` a name; standard input is closed, so Ludusavi never waits for a game list there. `--force` skips Ludusavi's confirmation; Ludusavi's own settings (backup folder, format, retention, cloud sync, which games are off) apply as set. The program gets the person's own environment (`outer_env::restore`) and no console window on Windows. Standard error is only logged (its last line); Ludusavi writes human warnings there.
- **Reading the answers** (`save_backup::parse_find`, `parse_backup`, `parse_backup_folder`), from Ludusavi's documented `--api` output (`docs/help/command-line.md`, `docs/schema/general-output.yaml`, `src/report.rs`, read 2026-11-14): `{"errors": {"someGamesFailed", "unknownGames": [...]}, "overall": {...}, "games": {<title>: {"decision": "Processed"|"Ignored"|"Cancelled", "change", "files": {<path>: {"bytes", "failed"?, "ignored"?, "error"?: {"message"}}}, "registry": {...}}}}`. Ludusavi leaves out fields that are false or empty, and prints nothing (or text) on some errors, so a blank or non-JSON answer is "no answer". `find` answers `{"games": {<title>: {"score": 1.0}}}`; the best score wins. A game missing from `backup`'s `games` means Ludusavi found no saves for it here. Ignored files don't count; failed files and registry keys make the backup "partly failed" with their count. `backups` answers `{"games": {<title>: {"backupPath", "backups": [...]}}}`. The fixtures in `moth-core/testdata/ludusavi_*.json` are copied from Ludusavi's own reporter tests and schema (plus one Portal 2 answer in the same shape), not captured from a live run.
- **What is kept.** `save_backups.json` in the data folder: `{"chosen_program"?, "games": {<appid>: {"at", "outcome": "backed_up"|"no_saves"|"not_known"|"failed", "failure"?: "not_started"|"timed_out"|"no_answer"|"entries"|"ignored"|"cancelled", "files", "bytes", "failed_entries", "title"?, "folder"?, "last_ok"?}}}`. A failure keeps the folder and the time of the last good backup. Ludusavi's `decision` is read apart: `Ignored` (the game is turned off in Ludusavi: "Turn it on there to back it up") and `Cancelled` or anything else that isn't `Processed` (Ludusavi stopped: "Try again"). A record from before that split says `skipped`, which reads as `ignored` (`#[serde(alias)]`). A failure kind this version doesn't know (written by a newer one) reads as `Failure::Other` (`#[serde(other)]`) and is worded like `no_answer`, so the whole file still loads after a downgrade. The line under "found no saves" / "doesn't know this game" reads "Backup ran {}".
- **The card.** Details shows a "Save backups" section when Ludusavi is found and the game is installed here or was backed up before: "Saves backed up 3 h ago" with the size, or "Save backup failed just now" with the reason and the last good backup, or that Ludusavi found no saves or doesn't know the game. Buttons: "Back up now" (waits for Ludusavi within the same limits, then a toast), "Open backup folder" (when Ludusavi named one), "Restore in Ludusavi". The words are `save_backup::card`; the section is `app/src/screens/card/SaveBackups.tsx` with the existing Details classes, no new styles.
- **Settings** › Tracking › Save backups (`SaveBackupRows.tsx`, `save_backup::settings`): which Ludusavi is used, "Choose Ludusavi…" (native file dialog) and "Forget", the switch, and while Ludusavi isn't found a link to its page.
- **Tests.** Pure parts in `save_backup.rs` against the fixtures; `save_backups.rs` runs a stand-in `ludusavi` shell script that prints the fixtures and records its arguments (the exact command lines above), one that hangs (killed at the limit) and one that is missing.
- *Unverified on a real machine*: no Ludusavi was installed where this was built, so no live run; the Flatpak start (`flatpak run`, and whether killing `flatpak run` at the limit stops the sandboxed Ludusavi) and the Windows `ludusavi.exe` answering on a pipe without a console are read from the docs, not tried.

## Language setting "auto" (2026-11-12)

`language` accepts `auto` ("Same as this device") as well as the 27 codes; the default stays `en`. `repo::resolve_language` turns the setting into a `Lang` through `moth_core::i18n::resolve`, using the device language the webview reports at startup (`set_device_locale`, fed from `navigator.language`, the only source that is reliable on Windows and Android) or, before that, the `LC_ALL`/`LC_MESSAGES`/`LANG` environment on Linux. `repo::language`, `ui_copy` and `shell_prefs` all go through it, so `ShellPrefs.language` and `.rtl` come out resolved. The setting itself stays `auto` in the synced settings, so each device resolves it on its own.

## Phone widget and playing line (G2, 2026-11-14, `src/phone_glance.rs`, `src/android_background.rs`, `moth-core/src/phone_glance.rs`)

A home-screen widget with tonight's pick and this week's hours, and an ongoing "Playing <game>" notification with a running clock while a game paired in Settings › Phone games is in front. No Compose or Glance: an `AppWidgetProvider` with `RemoteViews` and a plain `NotificationCompat` line. Kotlin decides nothing; written without an Android SDK here, so **uncompiled and not run on a phone** (see the list at the end).

- **The snapshot.** `moth_core::phone_glance::glance` turns Tonight's input and view (`tonight::tonight_input`, `tonight_view::build`, the same ones the Tonight screen uses) into `Glance`: "Tonight", the pick, the plan line, "This week", the week's hours label, the "of 14h played" label and the week against the weekly goal in percent. The pick is the first pick of the slot Tonight opens on: the one picked this evening, else "1 hour" (as `Picks.tsx`); the line is "About 1h tonight · Keep going" (the slot's hours and the pick's tag); with nothing to pick it is Tonight's empty note. The bar shows only with goals on (`goals_and_streaks`), as on Tonight; the week's hours come from `tonight_view::week_hours`, the number behind Tonight's total. Every word is translated in Rust (`tr`): the widget shows text as it is. The snapshot also carries the playing line's words (title per paired package, text, channel name and description) and the "Recording note" switch (`notify_recording`).
- **When it is written.** `phone_glance::write` writes `phone_glance.json` in the data folder (atomically) and answers whether anything shown changed. On the phone it runs: 3 s after start and every 15 minutes while Moth runs (`phone_glance::start`); on a nudge after a usage round that added sessions (`phone_games::round`), a device sync pass (`data_changed::announce`), a timer starting or stopping (`live::notify_changed`), a console sync in the routines thread, and when the window goes to the background (`RunEvent::WindowEvent::Suspended`), so the home screen shows what Moth just showed. One write at a time (`WRITING`). After each write Rust calls the plugin's `glanceWritten` (data folder, changed, whether the consoles want the job, the pending-log path); Kotlin keeps these in the `moth_usage` preferences, redraws the widgets when something changed and (re)schedules the periodic job.
- **The widget** (`MothWidget.kt`, `res/layout/moth_widget.xml`, `res/xml/moth_widget_info.xml`): about 3 × 2 cells, resizable, Night colours from `moth-night.css`, system fonts (RemoteViews cannot use the bundled ones). Tapping it opens Moth. `updatePeriodMillis` is 0: Rust and the background job redraw it. Before Moth has written a snapshot of the known version (`Glance.VERSION` = `moth_core::phone_glance::VERSION`) it says "Open Moth once to fill this in." Those launcher words (`widget_name` "Tonight", `widget_description`, `widget_empty`) are Android string resources because the launcher shows them before Moth runs: `values/` and one `values-*` folder per Moth language (Hebrew and Indonesian under the legacy `iw` and `in`, Serbian as `b+sr+Latn`, Chinese as `b+zh+Hans`); "Tonight" is the `ui` catalogue's word.
- **The background job.** The existing periodic job (`UsageWorker`, unique name `moth-usage-backfill`, 15 minutes) now runs while any of these wants it: mapped phone games (usage read), the consoles (G6), a placed widget (`UsageOutbox.schedule`; the widget's `onEnabled`/`onDisabled` reschedule it). Each run: the usage read as before, then the Rust pass, then the playing check. The Rust pass is `MothNative.backgroundPass` over JNI into this library (`android_background.rs`): Kotlin loads `libmoth_lib.so` itself, which starts nothing of Tauri, and passes `UsageOutbox.isUnmetered(context)` (`ConnectivityManager` + `NET_CAPABILITY_NOT_METERED`, backed by `ACCESS_NETWORK_STATE`) to both `backgroundPass` and `playingNote`. When the network is metered or offline, background network work (console checks, Drive/LAN sync, and LAN "playing elsewhere" probes) is skipped cleanly without recording sync failures, while offline work (usage reads, local folder sync, widget redraws, and local playing line updates) still runs. The pass makes the snapshot again when it is missing, from another day, older than an hour (`phone_glance::needs_refresh`) or new data arrived, and only while a widget is placed. Its log lines go to `android-pending.log` like the usage job's. A Rust panic is caught and becomes a log line; a library that fails to load leaves the job doing what it did before.
- **The playing line.** `moth_core::phone_glance::in_front`: a package whose last event is a resume with no pause after it is in front; a pause and a resume less than a minute apart keep the earlier start (as the session fold merges them); a resume older than 6 hours with no pause is not believed; of two, the one resumed last. `note` turns it into the line only for packages paired with a game and only with "Recording note" on. Kotlin (`PlayingLine.kt`) reads the last 6 hours of usage events for the paired packages, asks `MothNative.playingNote`, and shows or removes notification 7103 on channel `playing_on_phone` (low importance, no badge, silent, `setUsesChronometer` from the start of play, opens Moth). While a game is in front it looks again after 2 minutes (one-time work `moth-playing`), so the line goes soon after play stops; otherwise the periodic job looks every 15 minutes. Play on a card that opens a paired app (with usage access) asks for a look after 30 seconds (`checkPlayingSoon`), so the line comes without waiting. Nothing is shown when Android's notifications for Moth are off or the channel is blocked; Moth does not ask for the permission here (the existing asks do). The timer's own line (`phone_timer.rs`) is unchanged; its channel name and description now go through `tr` too. Usage access on means Play does not start a timer, so the two lines never show for the same play.
- **A look reads only since the last one (Nenad, 2026-11-24).** Each look used to read 6 hours of usage events
  (`LOOK_BACK_MS`), also on the 2-minute rechecks during play. Now `playingNote` goes through
  `phone_glance::playing_note`, which asks `moth_core::phone_glance::note_since_last_look` and writes `playing.last_look`
  into the snapshot: `read_from_ms` (the look's time less `LOOK_OVERLAP_MS`, 5 minutes, so an event Android logs a little
  late is still read) and the events a later look can still need. Kotlin reads from the later of `read_from_ms` and 6 hours
  ago; Rust adds the kept events, cuts them to the same 6 hours and runs the unchanged `note`, so the line, its start and
  its recheck are those of the full read. What is kept, per game, is the events from its last resume that starts a new
  stretch (none open and no pause within the one-minute merge gap): nothing before such a resume changes `in_front` after
  it, and a 6-hour window that cuts earlier does not change that. A game whose stretch ended more than the merge gap before
  `read_from_ms` keeps nothing. In practice that is the current stretch's resume plus its short pauses, a few events.
  Tests in `moth-core` run looks one after another (play started before the last look, a short pause across `read_from_ms`,
  an app switch and a quick switch back, a stop, a late look, a marathon past 6 hours, and 300 random timelines with looks
  from 30 s to 2 h apart) and check every plan against the full read. `read_from_ms` is absolute rather than a smaller
  `look_back_ms` because WorkManager can run a recheck much later than asked (Doze); a relative look-back would then miss
  events. When the paired games change (a pairing, a rename, the language), `phone_glance::write` drops `last_look`.
  Kotlin may have read the snapshot just before that rewrite and so read only since the old `read_from_ms`, while Rust
  then finds no kept events: that look can miss the line of a game in front since before then. **Kotlin passes where it
  read from (Nenad, 2026-11-25).** `playingNote` takes `readFromMs`, the start of the window Kotlin actually read (the
  later of `last_look.read_from_ms` and 6 hours ago, in the snapshot it read), and `note_since_last_look` calls the read
  whole when it covers the 6 hours or starts no later than the `read_from_ms` of the `last_look` Rust finds. A whole read
  records `read_from_ms` as the look's time less `LOOK_OVERLAP_MS`; any other records `READ_ALL` (0), so the next look
  reads 6 hours again and has the line and its start as the full read. Until then Rust guessed from the snapshot alone
  (a snapshot without `last_look` meant `READ_ALL`, android round 91), which two looks at once could defeat: the
  `moth-playing` worker and the periodic job both read the snapshot before one rewrite, the first to reach Rust recorded
  `READ_ALL`, and the second found that `last_look` and replaced it with its own short one, so no full read followed and
  the line stayed away until the game was resumed afresh (android round 96). Now the second look's read starts after the
  `READ_ALL` it finds, so it records `READ_ALL` too. In the other order (a look that read 6 hours after the rewrite
  reaches Rust first), the short read from before the rewrite starts before that look's `read_from_ms` and is whole.
  So a look that raced a rewrite loses the line for that look only; when that look hid the line it also asked for no
  2-minute recheck, so the line comes back at the periodic job's next look, within 15 minutes. A 6-hour read on a
  snapshot without `last_look` (a new snapshot, or the first look after a rewrite that no look raced) is whole, so the
  extra 6-hour read after it that the guess needed is gone. `tests/app_id.rs` checks that each `external fun`'s Kotlin
  argument types match the JNI types its export reads, in order (`Long` as `jlong`, `String` as `JString`, a Kotlin
  object as `JObject`), since the Kotlin is not compiled here.
  The kept events are not a widget change (`write`'s comparison leaves them out), and a snapshot from before has no
  `last_look`, so its first look reads 6 hours. A look that read nothing because there is no usage access or no paired
  package sends `""` instead of `[]`, and Rust then answers from the snapshot alone as before (no line) without the kept
  events, which would otherwise keep a line up after usage access was taken away. Uncompiled here: the `PlayingLine.kt`
  change (the read window from `last_look.read_from_ms`, passed on as `readFromMs`, and `""` when nothing was read), the
  `MothNative.kt` signature and the `android_background.rs` call (Android only); `playing_note` and the decision are
  tested on desktop.
- **Secrets in the background.** The plugin's Keystore code moved to `MothKeystore.kt` (same key alias, same AES-GCM layout); the app's `sealSecret`/`openSecret` and the background pass's JNI sealer (`sealForRust`/`openForRust`, base64 text, failures as `!key gone` or `!cannot open`) both use it. `proguard-rules.pro` keeps those two methods and `MothNative`'s native methods for the minified release build.
- **Delete all.** `phone_glance.json` is in the data-folder list; Kotlin's `forgetUsage` also cancels `moth-playing`, removes the line, clears the stored data folder and redraws the widget back to "Open Moth".
- **Unverified (no SDK, no phone here).** The Rust side, the JNI exports included, passes `cargo check` for `aarch64-linux-android` (with a stand-in C compiler for the build scripts). None of the Kotlin was compiled. To check on the phone: the widget appears in the picker with its translated name and fills in after Moth opens once; it redraws after play and after Moth goes to the background; it survives a reboot; the playing line appears within the 30 s after Play and within 15 minutes for a game started from the launcher, its clock counts from the start, and it goes within about 2 minutes after the game closes; nothing shows with notifications off; `android-pending.log` shows the `background` and `playing` lines; a release (minified) build still opens secrets in the background job.

## Games on your other devices (ROADMAP 1.5a, 2026-11-23, `src/playing_elsewhere.rs`, `src/peer_live.rs`, `src/lan_sync/`, `moth-core/src/playing_elsewhere.rs`)

Nenad's request: the phone shows a notification while a game is played on another of his devices (the PC, the Deck) and drops it when the session ends. Before this the phone showed such a game only inside the app ("recording on <device>" on Tonight) and, while Moth ran, as the timer's single "Moth is recording … on another device" line. Local-first, no push: no server, no FCM, no accounts. **Built, not verified on a phone**; the Kotlin is uncompiled (no Android SDK here).

- **Where the game comes from.** The `live` line a device puts in its sealed LAN hello (`moth_core::events::lan::PeerLive`: appid, name, start with pauses taken out), which `peer_live.rs` keeps per device for as long as the hellos repeat it (`LIVE_FRESH_SECS`, 150 s). It is never stored or synced through Drive or a folder, so a phone that syncs only that way gets no notification; a game line in those transports would be a new synced field and arrive minutes to hours late, so it was left out. The phone only dials out (§1.5), so it learns of the game on its own passes: the open app's pass over the saved peers every minute (`lan_sync::start`), and, while Moth is closed, a **hello-only probe** (`lan_sync::ask_live`): one sealed hello each way with `probe: true`, which the other side answers with its own hello and nothing else (`serve_one`), no events, no pass guard. The flag is the only addition to the wire and carries no data; a probe hello otherwise carries what a sync hello does. The answering device also hears the phone's own game from it. A current device counts a probe like a cover request, as a LAN pass with nothing new; an older one ignores the flag, starts a normal conversation and logs a dropped connection when the phone hangs up after the hello.
- **The decision** (`moth_core::playing_elsewhere::plan`, pure, wasm32-clean): one line per device whose line is fresh, titled "Playing {} on {}" (the game, then the device's name from the paired list, "another device" when unknown), no second row, a clock from the hello's start. No line for a hello under this phone's own device id (a copied data folder), nor for the game this phone records itself (its own line shows it). Ids 7110-7125 (`FIRST_ID`, `SLOTS` 16): a device's id comes from a hash of its id, the next free slot on a clash, so the same devices keep the same ids from look to look; every unused id of the range is removed at each look, so a line whose device went quiet or stopped goes without any memory of what was shown. Each line carries `timeout_ms` (20 minutes): Android removes it if no look shows it again, so a line cannot outlive its game by long even when no job can run. While a line shows, the plan asks for a look again after 2 minutes (`RECHECK_MS`). `should_ask` decides whether a look first probes: switch on, a saved peer, and nothing heard from any peer in 90 s (`ASK_AFTER_SECS`), so a look while the app runs never dials. `job_wanted`: switch on and a saved peer.
- **Showing it.** The phone's existing "Playing" look carries it: `MothNative.playingNote` (now with the keystore, for the sync key) answers the phone's own line plus an `elsewhere` part (`show`, `gone`, its channel), merged by `with_elsewhere` (the sooner recheck wins). `PlayingLine.kt` removes the `gone` ids, then, when allowed, creates channel `playing_elsewhere` ("Games on your other devices", low importance) and posts each line with the same builder as the phone's own (ongoing, silent, chronometer, opens Moth) plus `setTimeoutAfter`. Delete all removes the whole id range. The timer's old single line for another device's game (`phone_timer::Kind::Elsewhere`) is gone, so the same game is never shown twice.
- **When a look runs.** (1) The open app's LAN pass hears a game start, change or end (`peer_live::take_changed` in `tell_screens_of_peer_game`): it asks for a look (`checkPlayingSoon`, 30 s). (2) The periodic job (`UsageWorker`, 15 minutes) now runs the look on every run, not only with paired phone games, and is kept while the switch is on and a LAN peer is saved: Rust reports that together with the consoles as the job's `consoles` flag (`phone_glance::refresh`, `android_background::pass`). (3) While a line shows, the one-time recheck after 2 minutes. (4) The switch changes (`settings::set_setting_now`): a look soon and a snapshot write, so the job learns whether to keep running.
- **How fast.** App open: a game shows 30-90 s after the other device starts recording it (the next minute's pass, then the 30 s look) and goes 30-90 s after it stops or pauses there. App in the background: the same while Android keeps Moth's process running; once it is frozen or killed, the periodic job's look probes, so a game shows within about 15 minutes (WorkManager's period; longer if Android puts Moth in a rarely-used standby bucket), and a shown line goes within about 2-3 minutes of the session ending (the 2-minute rechecks, each probing). Phone idle (Doze): jobs and network wait for Doze's maintenance windows (minutes apart at first, then hours), so a game shows at the next window, or within about a minute of the phone waking when the 15-minute job is overdue by then; a shown line goes at the next look or 20 minutes after the last one, whichever comes first, and can come back at the next window if the game is still on.
- **Forgetting a device (Nenad, 2026-11-25).** `sync_peers::forget` also drops the device's entry from `peer_live` (`peer_live::forget`, matched by `owner_of`, so a pre-log `origin-` name is the same device), and `forget_sync_device` then runs `tell_screens_of_peer_game`: Tonight and Home lose the game at once (`LIVE_CHANGED`), and on a phone the look it asks for (`checkPlayingSoon`, about 30 s) removes the line, since the device's id is no longer used. Before, the line stayed, as "on another device" once the name was gone, until it went stale after `LIVE_FRESH_SECS` (150 s) and a later look removed it (elsewhere round 2). The forgotten checks on the hello paths keep it from coming back; a pass that checked just before the forget and records the hello just after can still bring it back until it goes stale, a window of microseconds.
- **The switch.** `notify_other_devices`, Settings → Notifications, "Games on your other devices", on out of the box, this device only (not synced). With the app's tracked permission denied (`notif_permission`, merged with the system's) the row says "Notifications are blocked". Kotlin checks the real state before every post: Android 13's permission, Moth's notifications on, the channel not blocked; removals happen regardless. "Recording notification" (`notify_recording`) now covers only this phone's own recording; its description no longer mentions paired devices.
- **Not done / to check on a phone.** Kotlin compiled and run; the probe against a real PC over Wi-Fi from a WorkManager job, including the sealed sync key opened in a fresh process; `setTimeoutAfter` restarting on each repost; the three latencies above; nothing posted with notifications off or the channel blocked; two devices playing at once giving two lines.

## Consoles from the phone (G6, ROADMAP 1.8, 2026-11-14, `src/unofficial_connectors/pass.rs`, `moth-core/src/phone_consoles.rs`)

The phone checks PlayStation, Nintendo and Xbox (the Microsoft-account connector) itself when no computer covers them, so console play is not late while the computer stays off. It uses the connectors exactly as the computer does (`sync_due` → `sync_one_recorded`: the experimental switch, auto sync, each connector's off switch and Moth's remote pause, the "Stopped working" version mark, the sign-in back-off) and the same 12-hour interval (`SYNC_EVERY_HOURS`), so the phone never checks more often than a computer would.

- **The rule** (`moth_core::phone_consoles::phone_checks`, ages in seconds, `now` from the caller): the connector's own check is due (never, or 12 hours ago; a clock set back counts as due), and not (a paired computer was heard from in the last 6 hours **and** another device wrote something about this console's account in the last 7 days). "Computer" is a paired device that is not a phone (`sync_peers::roster`, desktop or Deck). The second half matters: a computer that is on but never checks the Switch does not hold the phone back. PlayStation and Xbox write a poll to the console log on every check; Nintendo writes only when play changed, so after a quiet week on the Switch both devices may check it, which is harmless. Accounts come from the log targets (`console_of_target`: `console:me` is PlayStation, `console:xbox:<xuid>` Xbox, any other `console:<id>` Nintendo). On a computer the rule is unchanged (`ON_PHONE`).
- **Where it runs.** While Moth is open on the phone: the routines thread, every 30 minutes, as on a computer. While it is closed: the periodic background job's Rust pass (`unofficial_connectors::phone_pass` from `android_background.rs`), when Rust says there is console work (`background_wanted`: the switch, auto sync and a connected connector that is on). When the app is running in the same process the pass leaves the consoles to its routines thread.
- **No double counting.** Both devices write to the console event log, whose baselines decide what is new (`console_events.rs`, `events::console`), so two devices checking the same account in turn add each gain once.
- **Credentials on the phone.** Each device signs in on its own; tokens never sync. On Android they are sealed files (`<connector>_auth.json.sealed`) under a key in the Android Keystore (`MothKeystore.kt`), opened in the background pass through JNI because the Tauri plugin is not there. The key has no user-authentication requirement, so the job can open it while the phone is locked, but not before the first unlock after a restart (Android keeps app storage closed until then and WorkManager waits too). PlayStation (paste the token) and Nintendo (paste the link) connect on the phone as on a computer.
- **Desktop-only parts.** None in the sync path: network calls, the database, the console log, trophies and achievements files only. The Xbox sign-in uses a loopback listener and the browser (`xbox_live.rs`); on a phone Android may freeze Moth while the browser is in front, so that sign-in is unverified there (the connector is hidden until a Microsoft client id exists anyway). OpenXBL (`xbox.rs`) is a key connector of the store sync, not part of this pass.
- **Not done.** Background console checks, Drive/LAN sync, and LAN probes all check for an active unmetered network (`UsageOutbox.isUnmetered`) before running; battery limits still rely on WorkManager's own constraints and there is no "checked by this phone" note in Settings.

## Licences after the key: packs, codes, renewal, sync (2026-11-14, `src/licence_upkeep.rs`, `src/licence_net.rs`, `src/licences.rs`)

- **Why a separate network module.** Every call to the licence service (`worker-licences`, `https://licences.getmoth.app`) goes through `licence_net.rs`: https only (redirects too), a size cap and a timeout per call, and nothing at all while Moth's update manifest lists `licences` in `disabled_connectors` (`updates::remote_off`). The rest of the app never builds a client for it.
- **Pack downloads.** `licence_upkeep::download_missing` fetches the sealed pack of every theme a held licence carries a usable key for (`moth_core::licence::pack_themes`) when the data folder has none, or the stored one no longer opens with the current key. `theme_packs::import` checks the bytes with the key before they are stored, so a wrong or tampered file is never kept. A failed theme waits a day (`pack_retry_due`); a key added by hand retries at once. One pass runs at a time (a mutex), so a manual add waits for a background pass instead of fetching twice. When it runs: the `download_theme_packs` command after a key is added, the routines pass, and a `theme-packs` job after sync brings a licence. A background pass that added something announces `DataArea::Themes`; the page's `watchPacks` registers the packs again.
- **Signed packs, format 2 (2026-12-16, `moth-core/src/theme_pack.rs`).** A pack is `MOTH-PACK-2\n`, a 24-byte nonce, the XChaCha20-Poly1305 body (the theme id as associated data) and a 64-byte Ed25519 signature over everything before it. `open` reads the format line first, then checks the signature against `theme_pack::PUBLIC_KEY` (`verify_strict`), and only then decrypts with the theme key, so a buyer who holds a theme key still cannot make a pack the app takes. The pack key is its own key, not the licence or update key; its seed is `~/.config/moth/pack_seed.hex` on Moth's machine only. Contents gain `effect` (the theme's `effect.js`, run only in the sandboxed effect worker), passed to the page as `ThemePackView.effect`. Each refusal has its own `PackStatus`: `outdated` (a format-1 pack from 0.1.1-0.1.4), `newer` (a format this app does not read: update Moth), `unverified` (no or a bad signature), `refused` (signed, but not for the held key). A stored pack that does not open, a format-1 one included, is fetched again by `download_missing`, so a held v1 pack is replaced by itself. Format-2 packs are served as `/v1/packs/<theme>-v2.moththeme` (`licence_net::PACKS_URL` + `PACK_SUFFIX`, R2 bucket `moth-packs`, key `<theme>-v2.moththeme`); older apps keep reading `/v1/packs/<theme>.moththeme`. The licence worker serves any `<id>.moththeme` from that bucket, so no worker change was needed. Tests sign with a fixed test seed (`theme_packs::TEST_PACK_SEED`), never the real key.
- **Sealing a pack (`moth-core/examples/theme_tool.rs`).** From the themes checkout: `cargo run --manifest-path <moth>/moth-core/Cargo.toml --example theme_tool -- seal <theme-dir> <pack-key> <out.moththeme> <pack-seed-file>`. `<theme-dir>` holds `theme.css`, `spec.json`, optional `effect.js` and optional `images/*`; the folder name is the theme id. `keygen <file>` makes a new seed (mode 600, never overwrites); `packpublic <seed-file>` prints the `PUBLIC_KEY` line for `theme_pack.rs`.
- **Device-local state.** `licence_state.json` in the data folder holds when each theme's download last failed (and, for renewals, when each member key was last tried or found lapsed). It is never synced, is not written while Delete all runs, and is on Delete all's list.
- **Redeem codes.** `import_licence` takes a pasted token or a redeem code. A code (`moth_core::licence::redeem_code`) is exchanged for a token first (`licence_upkeep::token_for` with `licence_net::redeem`), before the writer job, so the network wait never holds the database writer; the token is then imported exactly like a pasted one. An unknown code (404), a used-up one (410) and no answer each have their own sentence.
- **What the Theme key field takes (2026-11-25).** Pasted text, a key file chosen with Load from file, or a key file dropped on the field all go through `licence_upkeep::token_for`, which asks `moth_core::licence::find_key` for the one key in the text: a `MOTH-LICENCE-1.<body>.<signature>` token or a `MOTH-XXXX-XXXX-XXXX-XXXX` code inside an email, after a `Key:` label, in quotes, wrapped over lines, with spaces, `>` quote markers or invisible characters inside it. Only the clean token is stored, as before. Two different keys in one text are refused, never guessed between (the same key twice is fine; a cut-off copy is ignored only when it is the start of the whole one). With no key, `find_key` says why and `licences::problem_text` turns that into a sentence: empty, too long (over 64 KiB, `licence::MAX_PASTE`), a file's location (`/…`, `~/…`, `C:\…`, `\\server\…`, `file:…`, `….mothlicence`; the text is only looked at, never opened), a cut-off token (a part missing, the body's JSON stopping short, or a signature that does not decode to 64 bytes), something shaped like a code but the wrong length, letters or groups, or two keys. Anything else keeps "Not a Moth key. Paste the whole text from the email.", and a whole token that `licence::read` refuses (another signer, a changed body) still gets it from `licences::import`. A `MOTH` followed by a dash or space is always the code's prefix, so `MOTH-ABCD-EFGH-JKMN` is a code missing a group (before, `redeem_code` read it as the 16-letter code `M0TH-ABCD-EFGH-JKMN` and asked the service). The scan is one pass with no regular expressions: a token's signature is read up to its 86 characters, so a word after it is never taken in, and neither part runs into a following `MOTH-LICENCE-1`. A signature that only reaches 86 across a line break or space and then runs straight on (`…K0E` cut short, then `Thanks`) is a cut-off token, not a whole one with a wrong signature: the next word filled it (licences round 6).
- **Key files (2026-11-25).** `load_licence_file` opens the native Open dialog (the page never supplies a path) and reads the chosen file through `bounded` under `licences::KEY_FILE_CAP`, the same 64 KiB as a paste: a path through `bounded::read_file` (a regular file only, so a FIFO or device cannot block it), a phone's `content://` file through the fs plugin and `bounded::read`. One byte over the cap is "That's too long to be a key." and nothing is imported; a file that is not UTF-8 has its bad bytes replaced and is then "Not a Moth key". A drop works the same way without the page ever naming a file: `on_window_event` hands the main window's drag-and-drop events to `licence_commands::on_drag_drop`, which keeps the first dropped path in `DroppedFiles` for 10 seconds and sends the page only `file-drag` (`FileDrag`: over, drop or leave, with the position in page pixels; Windows reports physical pixels and is divided by the scale factor, WebKitGTK already reports logical ones). When the drop lands on the field, the page calls `import_dropped_licence`, which takes the kept path once. A drop anywhere else is never read and goes stale.
- **Membership renewal.** `licence_upkeep::renew_due` runs in the routines pass before the pack downloads. The rule (`moth_core::licence::renewal_due`) is pure; this side stamps `tried_at` before the call so a crash or a hang cannot turn into a retry loop, imports a renewed token through `licences::import` (same id replaces, an older copy never wins), and records a 402 as `lapsed_at`. A renewal that made a key run longer, or packs that arrived, announce `DataArea::Themes`.
- **Licence rows sync.** A licence is the row `settings_values` `licence:<id>`; the `settings_values` entry in `set_events::SETTINGS` reads only those rows, so every display or device value still stays put. Last writer wins per id, except that `apply_row` keeps a longer-running copy over a shorter one with the same id (`licences::keeps_current`); the next `sync_settings` records it again. A row written by `apply_remote` queues `licence_upkeep::licences_arrived` with `db::after_commit`, so the page reloads its packs and the downloads start only once the sync write is saved. The old one-row `licences` value is read until `licences::migrate` moves it on the first write.

## Read caps for outside data (robustness pass 2, 2026-11-25, `src/bounded.rs`)

Every reader of data from outside the process now reads at most a fixed number of bytes: an HTTP body through `bounded::{body, text, json}` (a `Content-Length` over the cap is refused unread, and the read stops one byte past it), a launcher's file through `bounded::read_file`. One over the cap is an error that names the cap ("the answer is larger than 64 MB", "installed.json is larger than 4 MB"); both are translation keys ("the answer is larger than {}", "{} is larger than {}") and the size uses the units of `save_backup::size_text` ("{} MB", "{} KB"), kept a whole number. `bounded` has no language, so the errors stay English (`Refused::TooLarge` and the `FileTooLarge` inside `read_file`'s error) and are translated where a store sync records its failure for the person (`library_update`, `read_stores` and `update_key_store`, through `bounded::reason_in` with `repo::language`, as `key_http::Failure::sentence` is); only a failure whose outermost error is the refusal changes, and logs keep the English. Where a reader already answers fixed sentences (Steam sign-in and profile checks, the console connectors) it is that reader's "could not read" sentence. Nothing is written from it: a library answer fails the sync, a launcher file over its cap makes that folder's read unknown (`read_heroic_games_checked` answers `None`, the Epic Wine manifest is a failed read in the installed scan and `None` from `epic_installed_ids`), so no game is taken as uninstalled or removed. An Epic Wine manifest that is there but cannot be read or is not JSON (Epic rewriting it) is unknown in the same way; only a prefix with no manifest has nothing installed. Heroic's Amazon `installed.json` and `library.json` and `sideload_apps/library.json` follow the same rule (before, a half-written `installed.json` or sideload file read as nothing installed and took back every Amazon or sideloaded install, and a half-written Amazon `library.json` renamed every Amazon game to its product id, a different `local:` appid). `bounded::read_file` reads only a regular file: a folder, FIFO or device at a launcher's path is a failed read, never a read that blocks. On Unix it opens with `O_NONBLOCK` (and `O_NOCTTY`) and checks the type on the open handle, so the file checked is the file read even if the path is swapped for a FIFO in between (before, the type was checked by path and the path opened after, and a swap in that window blocked the open); `libc` is a direct dependency for those flags. Windows checks by path and then opens, as before. Each cap is the one the nearest reader of the same kind already used:

| Reader | Cap | Source of the number |
|---|---|---|
| Steam owned games, GOG and Epic library pages (`fetch::library_body`), Steam's public games list and profile (`steam_public_fetch`), Steam/GOG/Epic wishlists (`wishlist_import`), Epic and GOG play time (`store_playtime`), Heroic `store_cache/*_library.json` and Amazon `nile/library.json` (`launchers`), Xbox Live's title history (`xbox_live::titles`, through `unofficial_connectors::text_capped`) and OpenXBL's title list (`xbox::read_titles`, through `key_http::get_json_capped`) | 64 MiB (`bounded::LIBRARY`) | a whole library in one answer or file: the library import cap `data_io::MAX_IMPORT_BYTES` |
| Epic catalogue batches for titles and images (`fetch`), Steam achievements, schema and percentages (`steam_stats`), PlayStation, Nintendo and EA answers (`unofficial_connectors::text`), PlayStation trophies, Xbox Live achievement pages (`xbox_live`), itch.io and Xbox key connectors (`key_http::get_json`), the HowLongToBeat page and its script (`hltb`) | 8 MiB (`bounded::PAGE`) | Game Pass's 8 MiB for Microsoft's catalogue lists (`game_pass::MAX_BYTES`); a game's achievement list runs to thousands of entries, so the 2 MiB per-game cap was too tight |
| Steam `GetPlayerSummaries` (`fetch::fetch_profile`, the `steam_setup` key check), Epic's state-token check and GOG's per-game achievements (`fetch`), the appdetails and GOG product name lookups (`wishlist_import::lookup`), the umu database lookup (`proton_run::lookup`) | 2 MiB (`bounded::ANSWER`) | Steam `appdetails` and `release_check` (one game's answer) |
| HowLongToBeat's init and search answers (`hltb`) | 1 MiB (`bounded::LOOKUP`) | IGDB, the other game-length service (`igdb::MAX_BYTES`) |
| GOG and Epic sign-in and refresh (`fetch::token_answer`, `refresh_token`), Microsoft's token and the XSTS refusal (`xbox_live`), Google's sign-in (`drive_sync::token_call`), Steam's OpenID check (`steam_login_window::verify`) | 64 KiB (`bounded::SIGN_IN`) | Steam QR sign-in (`steam_qr::MAX_BYTES`) |
| Google Drive's file list (`drive_sync`) | 16 MiB | the Drive download's cap on the same API, `MAX_CHUNK_BYTES` |
| The problem report service's answer (`report_seam`) | 16 KiB (`bounded::OWN_SERVER`) | Moth's other server, the licence service (`licence_net::MAX_ANSWER_BYTES`) |
| Heroic `installed.json` (Epic, GOG, Amazon), `sideload_apps/library.json` and `store/timestamp.json` (`launchers`), RetroArch `.lrtl` logs and Dolphin `TimePlayed.ini` (`emulators`), Epic's `LauncherInstalled.dat` in a Wine prefix (`fetch::epic_installed_dirs`) | 4 MiB (`bounded::LAUNCHER_FILE`) | the installed-games scan's cap for launcher files (`installed_scan::MAX_FILE_BYTES`) |
| Legendary's per-game metadata records (`handoffs`) | 4 MiB | its own size check (`MAX_EPIC_RECORD_BYTES`), now also held while reading |

Already capped before this pass and left alone: `release_check` and `fetch::fetch_appdetails` (2 MB), IGDB and art JSON (1 MiB), Game Pass (8 MiB), Steam QR (64 KiB), the Bottles YAML (1 MiB), imports (64 MiB), licence tokens (8 KiB) and answers (16 KiB), theme packs (12 MiB), update manifests and installers, cover downloads, sync chunks (16 MiB), LAN frames and pairing frames, Ludusavi's output, launcher logs.

Judged safe and left as they are:

- **Files read whole without a cap.** `/etc/os-release` (root-owned and tiny), `/sys/class/power_supply` values, `/proc/<pid>/environ` (bounded by the kernel's exec limits), and files in Moth's own data folder (logs, state JSON, the keychain id, `google_client.json` in the data or build folder).
- **`unwrap`/`expect` that outside data cannot reach.** URL builders over constants (`fetch::gog_login_url`, `epic_login_url`, the Nintendo, PlayStation, Xbox and Steam OpenID authorize URLs); `getrandom` (the OS); `lan_sync`'s `last.expect` after `resolve_all`, which never answers an empty list; `merge::identity_root`'s `seen`, never empty; `schema_v20`'s unbounded name ranges; `set_events`' and `connectors::registry`'s constant tables; `stats::totals_by_game`'s map lookups of keys it just inserted; `numeric::round`'s parse of a float it formatted; dates built from valid dates (`year_view::facts`, `nintendo::DayPlay`); `data_io` and `first_run::picks` "checked above"; the avatar 404 response; mutex locks; test-only modules (`command_names`, `stub_http`, `test_support`, `launcher` test helpers).
- **Indexing and slicing.** LAN and pairing frames are length-checked before they are cut (`lan_sync` checks the header length, `pairing::ensure_proto` the first byte); text is cut on character boundaries (`events::lan::cut_to`) or at offsets found in the same string (`process_match`, `registry::value_line`, `emulation`); `build_stamp::date_label` only sees a time `parse` checked as 8+ digits; `dateutil::parse_dt`/`parse_date` only see stamps that `repo` already filtered with `try_parse_*` (sessions, snapshots) or dates Moth formatted itself.
- **Float sorts with `unwrap_or(Equal)`** (`game_rows` by hours, `first_run::picks`, `lutris_match`): Rust's sort may panic on a comparison that is not a total order, so a NaN there would; the values are hours, progress and similarity computed from validated, finite numbers. `stats::totals_by_game`, whose minutes come straight from session rows, now sorts a NaN total last instead of panicking.

## Library Platform filter lists devices (2026-11-26, `moth-core/src/library_view.rs`)

Nenad: the Platform section had no phone, and should pick up PS4, Xbox or a handheld by itself once one is connected. `platforms_of` now adds, to the store's operating systems, "Phone" (phone play) and every other device a game has recorded play on (`devices`, e.g. "PS5", "Switch"); the computer is left out because Windows, Mac and Linux already cover it. `platform_facets` lists the operating systems first, then "Phone", then the other devices by name. The frontend filter is unchanged (it matches `tile.platforms`), and a new device needs no code.

## Windows idle counts game pads (2026-11-27)

`GetLastInputInfo` sees only keyboard and mouse, so controller-only play was ended as idle at the last click. The Windows idle reading now also polls `XInputGetState` for the four pad slots each time; a changed packet number counts as input (`idle::PadWatch`, tested on any OS), and the idle time is the smaller of the two. Written against the windows-sys 0.59 signatures but not compiled on Windows here: the Windows CI `cargo check` is the proof. Linux is unchanged (X screensaver / compositor idle); whether a compositor counts a pad, and Steam Deck Game Mode, is unverified.

## Length that counts (2026-11-27, `moth-core/src/estimate.rs`, `moth-core/src/library_ops.rs`, `src/library_commands.rs`)

A game with HowLongToBeat times can count a longer length than the main story. The card's Overview shows a "Length that counts" choice: Main story (the default), Main + extras or Completionist.

- **Per game, no global setting.** `Prefs::length_choice` (`prefs_length_choice`, schema 23) holds `main`/`extras`/`complete` on the primary copy, like `prefs_manual_times`. Main story stores no row, so every existing game keeps its estimate. An unknown stored value reads as Main story. The table syncs through the event log (`set_events/`, `merge.rs`, `prefs_rows.rs`, `prefs_merge.rs`). `library_set_length_choice` writes it.
- **What it drives.** `game_rows::estimate_game` applies it with `EstimateGame::counting(length, source)`, so the queue finish dates, hours left, goal pace, game rows and the card all read the same estimate. The goal's own explicit length (`game_goals`, "How far") stays separate and still decides the goal's target.
- **Fallback.** If the chosen length has no time, the next shorter one counts: Completionist, then Main + extras, then Main story (`EstimateGame::start`). The card says which one counts ("No time for that length, so Main story counts.") and the estimate's basis line names it ("HowLongToBeat main + extras", "HowLongToBeat completionist").
- **Only HowLongToBeat.** `TimeSource::Person` and `TimeSource::Igdb` stay main story only. For them `counting` ignores the choice, the control is hidden and the card says "Only HowLongToBeat lengths can be chosen."
- **Step-up.** `pred_for` starts at the chosen length. A played amount past it still steps to the next length ("main + extras", "100%") and then to "done"; Completionist goes straight to "done".

## Wishlist prices (ITAD) (2026-11-27, `src/itad.rs`, `src/itad_key.rs`, `src/repo/prices.rs`, `moth-core/src/prices.rs`)

Prices for wishlist games come from IsThereAnyDeal (ITAD), with the person's own API key (`itad_api_key`, kept in the keychain like the IGDB key and wiped by Delete all data). Without a key no request is made to ITAD; the key-free CheapShark pass below still runs.

- **Terms.** ITAD's terms ask that the data is credited to ITAD, that Moth does not imply it is affiliated with or endorsed by ITAD, that the data is not changed, and that Moth does not compete with ITAD. So store links are stored and handed on exactly as ITAD sent them (the `url` of each deal, never rebuilt or shortened), amounts are ITAD's own integers (`amountInt`, or `amount * 100` rounded when it is missing), and a price is never converted between currencies. Wherever a screen shows these prices it must name ITAD and link to isthereanydeal.com.
- **Pure side (`moth-core/src/prices.rs`).** Plain data in, plain data out; dates and the currency are arguments. `parse_prices` reads `POST /games/prices/v3` (deals per shop, `historyLow.all`), `parse_history` reads `GET /games/history/v2` (times become UTC; a `null` deal is a withdrawn price), `parse_lookup`, `parse_title` and `parse_shop_id` read the lookup, `games/info/v2` and shop-map answers. All of them are tolerant: bad JSON or a wrongly typed field gives nothing, never a panic. `cheapest`, `sort_cheapest_first` and `is_lowest_ever` never mix currencies. `build_series` turns history rows into one step series per shop, the cheapest-per-day line (a shop's price holds until its next change; a withdrawn price drops out) and the point of the lowest ever, all in one currency.
- **Connector (`itad.rs`).** The key goes only in the `ITAD-API-Key` header, marked sensitive, never in a URL or the log (the log line is counts only). https only, no redirects, a 30 s timeout, a size cap. Every call checks the manifest pause (`itad`) and the `Gate` first, so Cancel and Delete all data stop it between calls. A 429 is answered by sleeping `Retry-After` once (when it is within a minute) and retrying; a second 429 or a longer wait stops the run. A refused key, a pause, a cancel or five failures in a row end the run; one game failing does not.
- **Matching, once per game.** A Steam appid is looked up by `app/<id>` against the Steam shop id found in `/service/shops/map/v1`; `gog:` and `epic:` games by title (`/lookup/id/title/v1`); `local:` games are not looked up. Then `GET /games/info/v2` is called once per matched game and ITAD's own title is cached in `itad_matches.matched_title`, so the screen can show which ITAD game a price belongs to. A game ITAD does not know is asked about again on the next run; a match is never asked again unless the person's game changes.
- **Key test.** `check_key` calls `GET /service/shops/v1` with the key in the header and is what `itad_key::save_checked` runs before anything is stored: 401 or 403 answers `KEY_REFUSED` for IsThereAnyDeal ("IsThereAnyDeal didn't accept this key. Copy the whole key and paste it again.", code `invalid`), any other failure answers "Moth couldn't test the key right now, so it wasn't saved. Try again in a moment.", and in both cases the key is not saved. Both are English catalogue keys; `set_itad_key` words them in the reader's language through `classify_named`.
- **Unknown games.** A game ITAD cannot match gets an `itad_matches` row with no `itad_id` and `checked_at` set, and is not asked again for 7 days (`MISS_RETRY_SECONDS`) instead of every run. Such a row is never priced and history answers `NoMatch`.
- **Pruning.** At the end of every refresh (also a stopped one) the price, low, history and match rows of appids not in the passed wishlist are deleted. An empty wishlist is not pruned, so a failed wishlist read cannot wipe the cache.
- **Date of the low.** prices/v3 gives the amount of the lowest ever but no date. `dated_low` (moth-core) takes the day from the lowest point of the loaded history series, only when the series is in the same currency and its lowest point is at or below the amount; otherwise the day is empty, because the real low is older than the fetched window. The amount always stays prices/v3's.
- **Prices, daily.** Games whose `checked_at` is older than 24 hours go in batches of 100 to `POST /games/prices/v3?country=XX`. A game that ITAD answers with no deals still gets a checked row (`checked_at` advances, the old prices go), so it is not asked every run. An empty, unreadable or failed answer for the whole batch changes nothing at all.
- **History, on demand.** `refresh_history` fetches `GET /games/history/v2?id=..&country=..&since=..` for the ONE picked game, through the Gate, at most once a day (`itad_matches.history_checked_at`). ITAD's default window is three months, so the caller passes `since` for the whole history. A valid empty array only advances the checked stamp and keeps the rows; an answer that is not an array is an error and changes nothing.
- **Deals panel (2026-11-28, `src/itad_commands.rs`, `moth-core/src/deals_view.rs`).** Prices left the Wishlist panel: Wishlist shows every wishlisted game with its stores and three orders (release date, A to Z, date added), no prices. `get_deals` / `refresh_deals` build the Deals panel from released, unowned wishlist games plus released DLC of owned games, biggest cut first. Released DLC rides in the `Wish` list handed to `refresh_prices`, which prunes everything not in it. History is fetched in `refresh_histories` straight after each price refresh (still once a day per game), so the chart needs no per-game command; `get_wish_prices`, `refresh_wish_prices` and `get_wish_history` are gone.
- **Deals status line (`moth-core/src/deals_note.rs`).** What the last price refresh did is kept as a record, not as text: `itad_last_check.json` (written only when a key is saved or the keychain cannot say; removed with the key; a `no_key` record from an older version is not shown) holds `at` (RFC 3339 with the device's offset) and an `outcome` (`no_key`, `key_locked`, `could_not_start`, `could_not_open_library`, `wishlist_unreadable`, `failed`, `done { looked_at, matched, unmatched, priced, failed, stopped, refused, paused }`). The failures carry no text: each is one fixed sentence in the reader's language ("Price refresh failed. Moth tries again later.", the keychain one is the `secret_store_locked` catalogue sentence) and the raw reason goes to the log only; a record from before that still has a `detail` reads and ignores it. `build_deals_view` words it with `deals_note::line(lang, …)` ("5 Dec 21:04 · 12 wishlist games, 10 found, 2 not found, 9 prices refreshed, 1 failed", the day in the reader's language); a count of 0 is left out except the wishlist games, so the line follows a language change. The plain-text `itad_last_check.txt` older versions wrote is ignored and deleted when the first record replaces it; a damaged record shows nothing. The `done` wording replaced the raw `itad: … matched` log line the panel used to show (still logged); its copy pass (review C1) gave it "wishlist games", "found" / "not found", "prices refreshed" and "IsThereAnyDeal didn't accept the key".
- **Schema 24** (new tables, re-run at open by `schema_v20::NEW_TABLES`): `wishlist_prices (appid, shop, amount_cents, currency, regular_cents, cut, url, matched_title, checked_at)`, `wishlist_price_lows (appid, amount_cents, currency, checked_at)` (ITAD's all-time low, no date because prices/v3 gives none), `wishlist_price_history (appid, shop, ts, amount_cents, currency, cut)` (null amount and currency = withdrawn) and `itad_matches (appid, itad_id, matched_title, source, matched_at, checked_at, history_checked_at)`. All four are cache: `Rule::Drop` in the sync merge registry, so each device fetches its own, and they are not in any per-table wipe list because Delete all data removes the database file. A changed ITAD id forgets that game's `checked_at` and history.
- **Tests.** The connector runs against `stub_http`, never the network: matching and the title cache, URLs kept exactly, the key only in the header, a 429 with `Retry-After`, a refused key, a cancelled Gate, an empty or failed answer changing nothing, and the history cache. The migration is covered by `schema_upgrade_tests` with 30 rows in each table.

- **View side (`moth-core/src/prices_view.rs`).** Pure: the stored rows in, the Wishlist panel's strings and numbers out (`WishPricesView`, one `WishGameView` per wishlist game, and `WishHistoryView` for the picked game's year chart and sale story). It owns the verdict words ("Lowest ever" .. "Full price"), the deal strength that drives the theme gradient, the discount, the meter position, "N above its lowest ever", "Checked 3 h ago" and the sale story. All words go through `tr`/`tr_with` (keys in `rust_keys.json`). Money is the store's own currency, written in `money()` the currency's way: a sign for EUR USD GBP CAD AUD NZD MXN BRL INR JPY KRW CHF PLN CZK SEK NOK DKK HUF RON TRY (after the number in languages with a decimal comma and for PLN, CZK, kr, HUF and lei; JPY, KRW and HUF without a minor unit), any other currency its code after the amount, and a price is never converted. `at_lowest` uses ITAD's recorded all-time low (same currency), never the lowest of the fetched window.
- **Commands (`itad_commands.rs`).** `get_wish_prices` (stored data only, never the network), `refresh_wish_prices`, `get_wish_history(appid)` (fetches the picked game's history first when a day old, then reads it), `get_prices_setup`, `set_itad_key` (tests the key with `check_key`, saves it, then starts the first check in the background), `clear_itad_key` (forgets the key and every stored price) and `set_prices_country`. Network work runs on its own connection in `spawn_blocking`, behind the Gate and a one-at-a-time guard. The daily check also runs in the sync after the wishlist import (`sync.rs`, `itad_prices`); ITAD is asked only when a key is saved, CheapShark either way. The log line is counts only.
- **Panel states.** `off` (no key), `error` (ITAD refused the key; Deals and the game card still list the prices there are, with the key error beside them) and `checking` (a check is running and nothing was ever checked) are kept in memory only (two atomics in `itad_commands.rs`): `error` stays until the next successful check or a new key and a restart finds it out again on the next refresh; `checking` is true only while a run is going and `ready`. `ready` is the only state that also gives the Wishlist dialog its "At its lowest price" filter (`coming_up_view` takes the at-lowest appids, `itad_commands::at_lowest`).
- **Country.** A device-local setting `prices_country` (`auto` or one of 42 codes in `moth_core::prices_view::COUNTRIES`, a test keeps the settings list equal to it). `auto` follows the system locale (`LC_ALL`/`LC_MESSAGES`/`LANG`, or the webview's locale the page reports), else US. It lives in the database, so Delete all data wipes it. The picker shows codes named by the page in its own language; ITAD decides the currency, so no currency is promised in the picker.
- **Frontend.** `wishPrices.ts` (`useWishPrices`, `useWishHistory`), `WishPanel.tsx`, `Radar.tsx`, `PriceChart.tsx` and Settings `PricesKey.tsx` read and write only through `MothApi`. The fixture adapter (`fixtureWishPrices.ts`) keeps `?prices=off|checking|error` and `?wishlist=empty`.
- **Radar and the Wishlist dialog.** Every wishlist game is listed: unreleased ones by date, released ones as "Out now" with their prices (no lookback cut for wishlist games; announced DLC keeps its 30-day lookback). `radar_entries` puts recent and upcoming entries first by date and long-released games after them, newest first; the panel shows `RADAR_LIMIT` (5), the rest go to "More on your wishlist". The dialog (`coming_up_view`) is chronological.

### Service keys shared between paired devices (`lan_keys.rs`)

The IsThereAnyDeal, SteamGridDB and IGDB keys are typed once. After each peer pass (`key_step`, right after the cover step) a device asks every saved peer for the keys it lacks: a second LAN connection whose first frame `{"op":"keys","have":[fields]}` is sealed under the sync key, answered by `ready`, one `key` frame per held key the asker lacks, then `end`. The asker saves only a key it does not have (never replaces), only for a field in the closed list, and only when it passes the same format check as typing it (`looks_valid`, `igdb_key::parse`); a forgotten device is answered with nothing. Store logins and the Steam, itch.io and OpenXBL keys are never sent. Whichever device connects lists the keys it holds; the other answers which it lacks, takes them, then sends the ones the connecting device lacks, so a key moves in both directions whichever side opened the connection (the PC may be the one that dials the phone). The swap runs at most every five minutes. A key changed on one device does not overwrite the other's: clear it there to take the new one. Both devices need this build.

## Key-free prices (CheapShark) (2026-12-07, `src/cheapshark.rs`, `moth-core/src/cheapshark.rs`)

Deals and Wishlist prices work with no key; ITAD stays the optional upgrade. Both write the same `wishlist_prices` rows. A CheapShark row is recognised by its link (`https://www.cheapshark.com/redirect?dealID=`), which CheapShark's terms require for every deal link, so no schema change was needed: ITAD's save replaces the game's non-CheapShark rows (and takes over a shop both list), CheapShark's save only touches rows it wrote and never overwrites an ITAD row for the same shop, and it stores its cheapest-ever price as the history low only when ITAD has no match for the game.

- **Terms kept:** descriptive User-Agent with the project mail, only wishlist games and released DLC, never a catalogue pass, no alerts endpoints. A `429` stores `blocked_until` from `Retry-After` (15 minutes when absent, at most 6 hours) and no call is sent before it.
- **When it runs:** in every price refresh, with or without an ITAD key: each store sync, Deals Refresh, after saving a key, the half-hourly routine pass (so a phone or a desktop with no store still gets prices; a locked keychain is reported instead) and after paired devices pass each other keys or dates. Game ids (Steam appid) or titles go to cheapshark.com; the Prices page in Settings says so. There is no switch.
- **Calls:** `/stores` once per run, `/games?steamAppID=` or `?title=&exact=1` once per game (the id is kept for good in `cheapshark_state.json`; a miss is remembered 7 days), then `/games?ids=` in batches of 25. A game whose stored prices are under 6 hours old is skipped, and so is one that was asked about in the last 6 hours and got nothing to store (`unpriced` in the state file), so the routine pass cannot ask the same question every half hour. One run looks up at most 40 games it has no id for; the rest wait for the next run. A lookup or batch that answers an error status or cannot be read is skipped (not remembered as a miss); only a rate limit, a pause, a stop or no connection ends the run. A run ends with the same pruning as ITAD's, so people without a key do not keep rows for games they removed.
- **Currency:** CheapShark answers in dollars only. Rows are converted to the picked country's currency at save time with the daily table from `open.er-api.com` (ExchangeRate-API open access, no key; credit line required in the panel and in Settings). A currency with no rate, or whose table is more than 7 days old, stays in USD. The USD mark shows only when the picked country's currency is not USD. `DealItem.approx` is true for a converted CheapShark row, so the panel can say "about". Rows are not re-converted when the country changes; the next refresh does it, as with ITAD.
- **Not built:** Steam's own price per country (`appdetails`) for exact Steam rows. A converted Steam row is therefore "about" too.
- **State file:** `cheapshark_state.json` (ids, misses, rates, block time) is wiped by Delete all with the other price files, and is not written once a wipe has started.

- **Games found counts this PC (2026-12-08).** A store with no sign-in and no import running counts the games its local read found (`SourceIn.found_here`) toward "games found" and "Continue with N games" on the stores screen. A sign-in or running import takes over, so nothing is counted twice. A disconnected store also counts, because disconnecting keeps its games.

## GOG Galaxy as a local library (`moth-core/src/installed/galaxy.rs`, `src/galaxy_library.rs`, 2026-12-06)

GOG Galaxy's `galaxy-2.0.db` (Windows: `%PROGRAMDATA%\GOG.com\Galaxy\storage\`) lists the owned games and play time of every store Galaxy is connected to, with no sign-in. Moth reads only the GOG and Epic rows (`gog_` and `epic_` release keys) and fills the same local-library slot Heroic's caches fill: a store with a sign-in replaces these rows like any store answer. Sign-in stays the way to a full Epic library; Galaxy only pre-fills.

- **Copy first.** The database is in WAL mode, so the file and its `-wal` (256 MiB cap; the db has a 2 GiB cap) are copied into a scratch folder, once more if either changed while copying; the `-shm` is not copied, SQLite rebuilds it. The copy is opened read-only with `trusted_schema` off, and every table the query reads must be a real table (a planted view of the same name is refused). Scratch folders are removed on drop and any older than an hour are swept before a read. The original is never opened for writing. A file that is not Galaxy's gives nothing.
- **Tables selected:** `LibraryReleases`, `LicensedReleases`, `ReleaseProperties`, `UserReleaseProperties`, `GamePieces`, `GamePieceTypes`, `GameTimes`. `ProductAuthorizations` (holds a client secret), `ExternalAccounts` and every other table are never selected.
- **Filter (pure, `galaxy::owned_games`):** owned, not hidden, shown in the library, not DLC. Galaxy writes `-1` for "not known yet": that is kept as unknown, not read as false. Game Pass and Family Sharing rows (`isOwned = 0`) are dropped. Steam, Xbox, Ubisoft and Origin rows are ignored here.
- **Titles:** the `title` piece, else `originalTitle`; sorting pieces are never used.
- **Minutes:** `GameTimes` only; a game with no row has no hours (not a measured 0). Negative values are unknown; values are capped at 1e9.
- **Source choice:** per store, the source that found more games wins (`galaxy_library::merged`), Galaxy on a tie because it carries hours.
- **Epic ids:** the release key holds Epic's artifact id (the launcher's app name). The Epic sign-in keys games by catalog item id, so a later sign-in may replace these rows under new ids; this is the same limit as the Heroic fallback and is not merged by title.
- **Not read:** Linux or Wine installs of Galaxy; the Epic launcher's own files beyond its installed-games manifests.

## Late and time-left numbers (audit S5, S6)

A game card can carry two verdicts that measure different things. The queue's "late" comes from the
planned weekly hours per game; a goal's verdict comes from play actually recorded (recent play for a new
goal, the run's own pace later). The queue's late callout therefore ends with the planned hours it
assumes, so the two are not read as one figure.

"Time left" is the length minus hours played on every screen, with hours merged across store copies
(`world::merged_progress`, which Plan applies too) and the open session counted.

Plan treats all store copies of a game as one game: one row, built with the functions the Library and the card use
(`world::queued_games`, `merged_progress`, `group_set_aside`, `days_quiet`, `lengths_of`, `library_ops::pin_of` and
`due_of`). The row goes under the running copy's id, else the first queued copy's, else the primary's, and takes the
primary's name; sessions, reminders, the last-played game and a game recording on another device are all mapped to that
id. Any copy dropped, finished, endless, hidden or installed counts for the game, and a typed main-story time is a length
like any other, for the goal list too. Several queued copies are one queue entry at the first one's place: Add adds
nothing while a copy is queued, Remove takes every copy, Move carries them together. The card's Move to front moves
whichever copy is queued and adds the primary copy only when none is.

A pin, finish-by date, release link and goal belong to the game, not to a copy. Card and Plan read them through one lookup
(`library_ops::held`, `pin_of`, `due_of`, `goal::goal_of`) that takes the first copy of the group holding the value, primary
first, and every edit from either screen writes the primary copy and clears the others. A goal is listed once per game, under
that row's id, and takes its length from the first copy that has a main time. A goal's "to go" is
different on purpose: it is measured against the length the goal names.

A typed main-story time replaces every other length on screen, but a goal can still name main plus extras or completionist,
so goal lengths alone (`world::goal_lengths`, used by the card's goal choices and progress and by Plan's goal list) keep the
fetched figure for those two.
A fetched length that is not longer than the one before it is left out. A goal saved on a length that is now
missing runs against the next shorter one, and both screens name that one (`goal::effective_length`).

The card shown for a game recording on another device is looked up under the Plan row's id but answers with the id that
device sent (`TonightInput::elsewhere_raw_appid`), because the frontend matches the two to show progress. The after-play
question reads the whole game too: queued if any copy is queued, with the merged hours and time left.

## Rationale moved out of code comments (2026-12-14)

- `db.rs`: WAL lets the UI read while the watcher, a sync or the cover filler writes; `synchronous=NORMAL` syncs at checkpoints, not every commit. The mode is stored in the file.
- `lib.rs`: `?w=240|480` on the art protocol serves a smaller copy for a tile or row (`art_thumbs.rs`), anything else the original. Covers are read on a blocking worker so a Library full of covers never stalls the window. `file_name()` strips leading path components, so a cover request can only resolve inside `art_dir`. The window is created hidden (`tauri.conf.json`) and shown at its last size and place unless the login entry started Moth with `--hidden` into the tray.
- `launchers.rs`: Heroic's `installed.json` is an object with an `installed` array (not a bare array) and has an empty `executable` for a game Heroic never resolved; it carries no title, so the name comes from the `store_cache` catalogue.
- `commands/wishlist.rs`: a wishlisted-but-unowned Steam appid has no `owned_games` or `local_games` row; an invalid id is a validation error, never a silent downgrade to a `local:` entry.
- `moth-core/src/process_match.rs`: two appids on one install directory log one session; the tiebreak is lexicographic so sessions land on the appid that already owns the history, independent of `HashMap` order. A plain `contains` also matched a shorter directory; a single trailing path component is not enough to match, and the tail must land on a path boundary.
- `moth-core/src/phone_glance.rs`: the `moth-playing` worker and the periodic job read the snapshot within milliseconds of each other, and a new pairing or rename rewrites it without `last_look` before either reaches Rust; the tests pin that no look reads an event twice.
- `fetch`: Steam's appdetails envelope for a requested id can be keyed by another id, so the body's `steam_appid` is not trusted for keying. An unsuccessful genre lookup is never cached as "no genres"; unparseable release text ("Q1 2026", "TBD") is cached raw but stays retryable. Epic's catalog carries `DieselGameBox` (wide) and `DieselGameBoxTall` (portrait, the cover we want).
- `licence/paste_tests.rs`: 86 base32 characters hold 516 bits, 512 for the signature and 4 that must be zero.
- `moth-core/src/planner.rs`: release-soon boundary is `RELEASE_SOON_DAYS = 7`; weeks are `ceil(days/7)`; unparseable release text is never labelled "upcoming".
