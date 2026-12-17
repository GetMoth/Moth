# events — the append-only event log

Pure, wasm32-clean. No clock, file or network access: wall time is always an argument.
Rationale and decisions: `INGESTION_SPEC.md`, `SYNC_SPEC.md`, `SPEC_RECONCILIATION.md` §3.

- **Identity.** `EventId = device + seq`. A device only ever numbers its own events, so ids never
  collide between devices. Two different events under one id (a bug or a copied device) resolve
  the same way in `EventLog`: the one that sorts first by (hlc, json) is kept. The SQLite store keeps
  whichever arrived first (`INSERT OR IGNORE`).
- **Order.** `Hlc` (wall ms, counter, device) is a hybrid logical clock. The `horizon` module is the
  clock policy: `beyond` says whether an event is dated more than `HORIZON_MS` (5 minutes) past this
  device's clock, `summarize` counts such events per device, `describe` words it for the Sync
  problem. The importing layer holds those events back instead of storing them. `Writer::last`
  exposes the writer's newest stamp. `Clock::observe` is not used in production.
- **Merge.** `EventLog` is a set keyed by `EventId`. Insert and merge are idempotent, commutative
  and associative; every derivation reads the set, never arrival order.
- **Undo is an event.** `Reverted` / `Restored` point at a target; the newest of the two (by hlc)
  decides. Nothing is deleted, so a revert can itself be reverted.
- **Singletons** (queue order, plan pins, settings, shelves) are `Set{key,value}`; the newest live
  one wins, and reverting it falls back to the previous.
- **Console snapshots** are raw facts. Two devices polling one account produce the same
  (account, title, at); `snapshots()` keeps one. Sessions are derived from them elsewhere.
- **Precision vs attribution.** Precision is how good the time is; attribution is how sure we are
  of the game. They are separate fields.
- **Versions.** Each event carries `schema`. An unknown event kind is kept as `Payload::Unknown`
  and written back unchanged. A known kind that fails to parse is an error for the current
  schema and kept as unknown when it came from a newer one. Unknown `source`, `precision` or
  `attribution` values are not tolerated yet: adding one needs a schema bump and a reader first.

- **Unknown fields (A17).** `Event.extra` holds unknown envelope fields and `payload_extra` unknown fields of a known kind's data; both are written back, and two copies that differ only there are different events (canonical JSON, sorted keys).
- **Skew (`skew.rs`).** `decode`/`encode` read and write a set value for the columns a version knows; `hold_back` keeps refused values out of what is recorded back. **LAN (`lan.rs`, `frame.rs`).** Protocol 2: `Hello`, `plan_offers`, and a client nonce in every frame's authenticated data.

Chunk files, the sessions migration and storage live in `src-tauri` (see its README).

## Sessions on the log (step 1 of the migration)

`SessionRecorded` carries every field of a `sessions` row verbatim (times as the stored text,
`minutes` as stored, and `recovered` when crash recovery set its end). `SessionAmended` is a partial patch (appid, start, end, minutes, edited,
flagged, `clock_off` and `clock_kept`) applied oldest first by (hlc, id); `clock_off` marks a session written by a device whose clock ran ahead, `clock_kept` answers it for good and wins in any arrival order (`SessionState::clock_flag` is the open mark: not kept, not edited); a removed session is a `Reverted` on its recorded event.
`sessions::project` is the one derivation; the SQLite side (`src-tauri/src/session_events.rs`) calls
it for one session after each write and for the whole log when verifying.
`sessions::classify` maps the old `sessions.source` text to a `Source` and `Precision`
(nintendo and playstation rows are `Derived`; `android_usage` rows are `AndroidUsage`/`Measured`).

## Consoles on the log (step 2 of the migration, `console.rs`)

Two raw facts, both under the event target `console:{account}` (PlayStation's account key is `me`;
Switch's is the connector's user id, `unknown` when it has none):

- `ConsoleSnapshot` is one reading of one title: PlayStation a lifetime total (`day` empty), Switch
  one day on one console (`day` as `YYYY-MM-DD`, `title` the raw application id, `offset_secs`).
- `ConsolePoll` is one sync: its time, the titles it could not read and the titles it dropped.
  `fresh` starts the account's history over (a different PlayStation account signing in).

A snapshot is stored only when it differs from the last one stored, or when the title is waiting
for a lower reading to be confirmed (the repeat is the confirmation, so it must be kept).
`snapshots()` collapses the same reading seen by two devices: one per (account, title, console,
day, at, total), lowest id wins.

Xbox Live accounts (the Microsoft route, G5) use the same two facts under `console:xbox:<xuid>`: the
snapshots carry the device "Xbox", `psn_fold` folds them with the same rule, `xbox_derived` names their
gains (source `xbox`, basis `xboxlive:{account}:{appid}:{poll time}`) and no table mirrors them.

EA app accounts (G9) do the same under `console:ea:<user id>`: titles are `ea:<game slug>`, the
snapshots carry the device "PC", `ea_derived` names their gains (source `ea`, basis
`eaapp:{account}:{appid}:{poll time}`). `classify` gives `ea` rows `User`/`Derived`: there is no
`EaPoll` source yet, since an unknown source value would make an older Moth refuse the event.

`psn_fold` replays the polls oldest first through `psn::plan` (`since` is the previous poll, `now`
the poll's time) and rebuilds the `psn_minutes` baselines (previous and lower) plus every gain.
Polls with the same time are merged, so a poll and its lower-reading repeat are one poll.
`switch_days` / `switch_plays` give the latest reading per (console, date, game); `switch_facts`
uses `nintendo::changes`. Every gain stays `Derived`; the lump threshold (INGESTION Q2) is open.

The tables are still authoritative: `merge.rs` re-keys and sums `psn_minutes` rows, and the
planners still write sessions. Events are recorded alongside and the fold is tested to agree with
the table rule. Making derivation authoritative needs merges as events first.

## Deriving sessions from readings (`derive.rs`)

A session made from a console reading carries `basis` on its `SessionRecorded`: for PlayStation
`psn:{account}:{appid}:{poll time}`, for Switch `switch:{account}:{console}:{date}:{application id}`.
`psn_derived` and `switch_derived` list what the readings in the log add up to (a PlayStation gain is
found by the same fold as the baselines); `bases` collects the bases of every recorded session,
removed ones included, and `uncovered` keeps the derivations with no session yet. A session the
person removed or moved therefore never comes back, and sessions from before bases existed are
matched by place instead (`Legacy`). A device's own polls are skipped for PlayStation (`polls_of`),
since it applied those as they happened.

## Game links as sets (step 3, `sets.rs`)

"These copies are one game" is `Set{key: "identity:{appid}", value: canonical}`; a null value clears
the link. `sets::latest` gives the newest live value per key (a revert falls back to the one before),
`identities` the appid -> canonical map. A merge records its link the same way, so a merge is a set,
not a separate kind. The merge still moves the data rows itself (tables stay authoritative), and
undoing the link does not move them back.

## Lists and settings as sets (step 4)

Queue, plan pins, due dates, reminders, shelves (and their games) and the Settings page's toggles and
values are `Set{key: "pref:{table}:{key columns}", value}` with one set per row; a null value is a
removed row. `sets::present` gives the live rows, `sets::changes` what to write to match a table.
Order is a value (`position`), so two devices moving the same game resolve by the newest set.

`shared_games` (appid -> name) is a mirror list: each store sync rebuilds `owned_games` per device and that table is not synced, so the
app copies the games a store account owns into `shared_games`, and that list is what travels to a device with no store connector. It
is a plain unprofiled list to this crate; the mirroring is in `src-tauri/src/repo/library.rs` (see the src-tauri README). `shared_minutes`
(appid -> the store's lifetime minutes) travels beside it as its own list so an older build never sees a changed value shape; it only
rises (`MAX` on both the mirror and the apply path) and waits for its `shared_games` row.

`profile` (name, handle, avatar) is an ordinary list to this crate: `pref:profile:<profile id>\u{1f}<field>` with a string value, three rows at most, newest set wins. The avatar value is a small base64 PNG (or an empty string once removed); it is validated, written to `avatar.png` and kept from echoing back in `src-tauri` (see its README, "Profile picture").

## Sync chunks (`chunk.rs`)

What a device puts in the shared folder (SYNC_SPEC). One chunk holds one device's own events with
sequence numbers in `first..=last`, as JSON lines, sealed with XChaCha20-Poly1305. File layout:
`MCH1` + format byte + 24-byte nonce + ciphertext. The device and range are authenticated data, so a
chunk copied into another device's folder or renamed does not open. The nonce is an argument (fresh
random bytes per chunk) so the module does no I/O and builds for wasm32.

`open` trusts nothing: size cap, magic, format (a newer one is refused, not guessed), authentication,
then every event must belong to the device and sit inside the range in strictly ascending order.
Unknown event kinds are kept. `parse_chunk_name` accepts only `chunk-{first:012}-{last:012}`, so temp
files and strays are ignored. `SyncKey` has a redacted `Debug` and a grouped-hex code for typing or a
QR code; where the key is stored is the transport's concern.

`SyncKey::fingerprint` (sixteen hex digits, the tag of a fixed message sealed under the key) names a key
without revealing it; transports keep one export position per fingerprint.

`sets::is_unrecorded_seed` decides whether a row the app created itself (nobody edited it, the log has
never carried a value for its key) is recorded with wall time 0 so that any real value wins.

`sets::latest_by` / `present_by` take a key-normalising function, so sets written under different
spellings of one key compete as one (the same row under another profile id).

`sessions::prelog_device` names the stream a device publishes its pre-log history under (`origin-<device>`, the id
of an adopted row is `origin-<device>:<row id>`), and `owner_of` maps a stream back to its device. `twins::find` is the
pure pair detection for P9: sessions from different devices (a stream counts as its device) that start at the same
instant, minus pairs already decided (`twins::pair_key`); a merge is suggested only when game, place and length agree.

## Compaction (`compact.rs`)

The local log drops what no future fold can need. Everything is relative to a cutoff `c = now - WINDOW_MS` (90 days, confirmed by Nenad on 2026-11-24), where `now` is `safe_now`: the clock, capped by the newest event the log holds and by the oldest contact with any non-forgotten paired device (a device never heard from skips the run, as does a log holding an event this build cannot read; a skipped run is marked `log_compaction_skipped_at` in the `install` table and not retried for an hour, instead of re-checking on every sync pass). A device away longer than the window therefore cannot return to a log that compacted past what its late reverts need and to `hlc.wall_ms`; `plan` returns the ids to drop and `without` applies them, so a test can fold both logs and compare.

A set of key `K` older than `c` is dropped unless:

- (a) it is the newest set of `K` in any state, so a removal (null) is kept and a late seed or old set cannot beat it;
- (b) it is one of the `KEEP_BASES` (2) newest live sets of `K` older than `c`, which is what an undo or a late revert of the newest falls back to;
- (c) a Reverted or Restored event dated `>= c` targets it;
- (d) its schema is above `CURRENT_SCHEMA`.

A reverted session `T` goes, with the `SessionAmended` events aimed at it, only when `T` is currently reverted, has no `basis` (a derived session keeps its record so it is not derived again) and `T` and every event aimed at it are older than `c`.

Never dropped: Reverted and Restored events, the highest seq of each device or stream (the sync position), console events, Unknown payloads, anything dated `>= c`, held events. Idempotent: a second plan over the result is empty.

Invariant, kept by the app and not checkable here: no new control may target an event older than the window. An undo only aims at the newest event of a key or at something done recently, and a late Reverted of a base is covered by the second kept base; reverting both kept bases would fall back to a dropped set. The tests generate only logs and later events that respect it. `compacted_through` is the highest removed seq of a device; `shared_id::differs_from_log` uses it so an own chunk that still holds removed events is not taken for another install's.

## Packing own chunks (`repack.rs`)

After compaction a device packs its own old chunks into a few large ones ("pieces", its snapshot in the shared place). This module decides which, from names and sizes only; `src-tauri/src/repack.rs` reads the log, seals and deletes. A piece is an ordinary chunk named by the range it replaces, holding what the local log still has of that range, so readers need nothing new.

- `limit` is the lowest of the export position, what the own-id check has compared, what the log holds and the last seq before the first own event younger than `SETTLE_MS` (7 days).
- `chain` takes the listed names that tile from seq 1, the widest name at each start that ends within the limit; a gap ends it, and repeated names count once. Taking the widest keeps a name left inside a piece by a failed removal from ending the chain.
- `pieces` walks the chain: a chunk is settled when it holds at least half of `PIECE_BYTES` (2 MiB) of surviving events and is not `shrunk` (its file at most a quarter larger plus 4 KiB); settled chunks stay; the others are grouped in order up to `PIECE_BYTES`; a group of two or more, or one shrunk chunk, becomes a piece. Pieces start and end on chunk boundaries, so the names still tile and the export position still names a chunk end.
- Stable: a plan carried out leaves a plan that is empty (property test over random chains); only the newest partial piece is rewritten as new chunks settle.
- `inside` says which listed names a written piece replaces; `leftovers` names the listed names inside a wider chain name, each with that name. The transport removes one only after reading the piece back and finding, within the leftover's range, the leftover's events less those compaction removed (at or below the mark and gone from the log); anything else keeps it. This cleanup is new: before it, leftovers inside a piece's range were never removed. It only removes files whose events a written, read-back piece already covers.
