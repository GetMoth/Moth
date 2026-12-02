# Library imports from other trackers and launchers

Each module turns one program's file into the same `ParsedImport` rows a CSV or a Playnite export
gives (`data_io.rs`). From there src-tauri runs the one import path every row source shares
(`src-tauri/src/data_io.rs`, `import_parsed`): a name already in the library is matched (`plan_import`,
`name_key`), a name that fits several games is held for a question, everything else becomes a
`local:` game, a close name is listed as "maybe the same game" (`same_guess.rs`), and the whole
import is one undo. The rules (Nenad, 2026-11-08, as for the Playnite import):

- Hours from a file are a "before Moth" baseline, and they are not used for a game whose store
  already reports minutes (`write_hours`, counted as "Kept the store's hours").
- A matched game's hours from an earlier import are replaced by the file's (Undo restores them).
  When that changed at least one game's number (`hours_replaced`), the report's note says how many
  instead of "Nothing you had was changed" (`data_copy.rs`, `import_note`). Decision: Nenad,
  2026-11-24 (imports review round 1).
- A file's status only fills in what you have not set (`apply_status`): Finished and Dropped never
  get overridden, Wishlist is set only on a game the import added.
- Tags, categories, ratings, platforms and dates are not imported.
- Every row that is not used is a skipped row with its reason, and a note about the whole file
  (a RAWG page that is not the last one) is listed with the report's conflicts.
- At most 50,000 games are read from one file (`MAX_GAMES`). Playnite, RAWG JSON, Infinite
  Backlog, Bottles and Faugus refuse a larger file whole; a plain CSV (and a RAWG CSV, read the
  same way) imports its first 50,000 games and stops, and the report lists "Moth imported the
  first {} games; this file lists {}." with the conflicts, so the person knows the first ones did
  come in. Like the CSV path's other report lines it is English and has no translation key.
  Decision: Nenad, 2026-11-24 (imports review round 1); the line's wording, 2026-11-25.
- A name with no letter or digit (`???`, `-`, `…`) is a skipped row, "No game name", in every
  importer (Playnite, RAWG, Faugus and Bottles as the spreadsheet path and Infinite Backlog do):
  its `name_key` is empty, so such rows would otherwise fold into one game and match any known
  game whose name has no letter or digit. Letters of any script count (Japanese, Cyrillic,
  accented names import). Decision: Nenad, 2026-11-24 (imports review round 3).

Messages are worded through `tr()`, so a parser takes the `Lang`.

## RAWG (`rawg.rs`)

Checked 2026-11-14 without a RAWG account; nothing here was tried against the live site.

- **What RAWG offers.** A CSV export page at `rawg.io/settings/export` is mentioned by third parties
  (AlternativeTo's feature list, a SearchToPlay feature request), but its columns could not be seen.
  The public API has `GET /api/users/{slug}/games?statuses=…` with the statuses `owned`, `playing`,
  `beaten`, `dropped`, `toplay` and `yet` (rawgpy 1.0.3 `rawg.py` `user_games`, orels1/rawger
  `src/users.js`). A response page is `{count, next, previous, results: [game, …]}`.
- **What Moth reads.** A saved page, a list of saved pages, or a bare list of games; each game's
  `name`, and its status from `user_game.status` (or a top-level `status`). Whether `user_game` is
  filled for the list's owner is not confirmed, so a game without a status takes the one status
  the page was asked for (`statuses=beaten` in its `next` or `previous` link), or else the file's
  name when it is a status word (`beaten.json`, which the help panel asks for). A page whose `next`
  link is set adds a note saying which page to save next.
- **CSV.** Read like any spreadsheet (a Name or Title column), with RAWG's words for the status.
- **Statuses.** `beaten` → Finished, `dropped` → Dropped, `toplay` → Wishlist; `owned`, `playing`
  and `yet` carry nothing, because Moth works those out from play. RAWG's site labels `dropped` as
  played but not beaten; it is mapped to Dropped as its name says.
- **Hours.** None. A game's `playtime` in RAWG is the average across all players, and
  `added_by_status` counts everyone's libraries; neither is yours.

Sources: <https://pypi.org/project/rawgpy/1.0.3/> (`rawgpy/rawg.py`, `rawgpy/user.py`), <https://github.com/orels1/rawger>,
<https://alternativeto.net/software/rawg/about/>, <https://rawg.io/apidocs>.

## Infinite Backlog (`infinite_backlog.rs`)

Checked 2026-11-14 without an Infinite Backlog account; infinitebacklog.net was not reachable from
the build machine.

- **What it offers.** A CSV export of the game collection (its release is mentioned in the ResetEra
  thread "Infinite Backlog may well be the best app for managing game logs/collection"; where the
  button sits was not seen). The file is named `InfiniteBacklog_GameCollection_<date>.csv`.
- **Columns.** Taken from a script that reads a real export (DanteCampos/Backloggd-Import,
  `importing.ipynb`, December 2025): `Game name`, `IGDB ID`, `IGDB Edition ID`, `Platform`, `Type`,
  `Ownership`, `State`, `Format`, `Digital service`, `Subscription`, `Playtime`, `Completion`,
  `Times completed`, `Completion date type`, `Rating (Score)` and the other ratings, `Last updated`,
  `Tags`, `Game Edition name`, acquisition and condition columns. Moth reads `Game name`, `Playtime`,
  `Completion`, `Times completed`, and `Ownership` / `State` for a wish.
- **Play time.** Minutes: that script turns `Playtime` into hours with `// 60`. A plain number is
  read as minutes; a written duration (`12h 30m`, `1:30`) is read as such. This is the least sure
  part: if a real export turns out to hold hours, `hours_of` is the one place to change.
- **Completion.** The script's mapping lists the values `Completed`, `Beaten`, `Dropped`,
  `Unfinished` and `Continuous`. Completed and Beaten → Finished, Dropped → Dropped, Continuous →
  Endless (`ImportStatus::Endless`, added for this), Unfinished → nothing. A row with no completion
  but `Times completed` of at least one is Finished; an `Ownership` or `State` that mentions a wish
  is Wishlist. The values of `Ownership` and `State` themselves are not known.
- **Platforms.** The export has one row per game and platform. They become one Moth game through the
  usual duplicate rule (`plan_import`: the larger hours are kept, counted as Duplicates).

Sources (Infinite Backlog): <https://github.com/DanteCampos/Backloggd-Import>,
<https://www.resetera.com/threads/infinite-backlog-may-well-be-the-best-app-for-managing-game-logs-collection.810840/>.

## Bottles (`bottles.rs`, `yaml.rs`)

Checked 2026-11-14 against Bottles' source (bottlesdevs/Bottles, `main` at e1cae9a, 2026-11-10).

- **Where.** `Paths.base` is `$XDG_DATA_HOME/bottles` (`~/.local/share/bottles`; the Flatpak's is
  `~/.var/app/com.usebottles.bottles/data/bottles`). In it: `library.yml`, `bottles/<name>/bottle.yml`
  and `process_metrics.sqlite` (`bottles/backend/globals.py`). src-tauri looks in those places
  (`installed/locations.rs`, `bottles`) and only asks for a file when none holds Bottles' files.
  A picked `library.yml` brings the `bottles/` folder next to it; any other picked `.yml` is read
  as one bottle (or as the Library, when it has no `Name:` or `External_Programs:` key).
- **`library.yml`** (`backend/managers/library.py`): a mapping of uuid → entry, each entry with
  `id` (the program's id), `name`, `bottle: {name, path}`, `icon`, `thumbnail`, and for umu games
  `source: umu`, `source_id`, `store`. Written with PyYAML `safe_dump` defaults.
- **`bottle.yml`** (`backend/models/config.py`, `BottleConfig.dump`, indent 4): `Name`, and
  `External_Programs`, a mapping of uuid → program with `name`, `executable`, `path`, `id`,
  `folder`, `removed` and launch options (`frontend/views/bottle_details.py`,
  `frontend/widgets/program.py`).
- **Play time** (`backend/managers/playtime.py`): table `playtime_totals` with `bottle_name`,
  `program_name`, `total_seconds`. src-tauri reads it read-only (`immutable=1`, so time Bottles
  has not checkpointed out of its WAL yet may be missing); it is matched by bottle and program name.
- **What becomes a game.** Each program in `External_Programs` and each Library entry, once (a
  Library entry whose id is a program already read is not counted again). Left out, as skipped
  rows: programs with `removed: true`, store launchers and installers (`is_launcher`: Battle.net,
  EA app, Epic, GOG Galaxy, Ubisoft Connect, Rockstar, Amazon, Wargaming, Steam, itch, and
  `unins*`, `setup`, `*installer*`, redistributables). No statuses.
- **Not read.** Programs Bottles finds on its own from Start-menu and desktop `.lnk` shortcuts
  (`manager.get_programs`) are not stored in `bottle.yml` until the person edits them or adds them
  to the Library, and reading `.lnk` files is left out. The bottle a game came from is not stored
  either: `local_games` has only an appid and a name.
- **YAML.** moth-core has no YAML crate; `yaml.rs` reads the block style PyYAML writes (folded
  long lines, `\xE9` escapes in double quotes, indentless lists, flow `{}`/`[]`) and refuses the
  rest with a line number. A bottle that cannot be read becomes one skipped row; a Library that
  cannot be read fails the import.
- **Limits.** Reading costs time in step with the file: a quote or a bracket that runs over many
  lines is scanned once, not again for each line it adds. Anchors and aliases may copy at most
  about a million nodes plus bytes of text in one file, and an alias may not nest past twice the
  depth limit (64); more is refused with a line number, so a few hundred bytes of aliases that
  double at each step cannot fill the memory. PyYAML's `safe_dump` writes anchors only for an
  object it meets twice, which Bottles' files do not hold.
- **Size cap.** The reader keeps about 32 bytes per line or empty item, so a 64 MiB file (the cap
  for any imported file) of newlines would take about 2 GB to read. Bottles' own files are a few
  KB, so each `library.yml` and `bottle.yml` is capped at 1 MiB (`MAX_FILE_BYTES`, 1,048,576
  bytes; a file of exactly that size is still read). src-tauri checks the size before reading and
  stops one byte past the cap in case the file grew; `parse` checks the text again. A file over
  the cap is not read: it becomes one skipped row ("This bottle's bottle.yml is too large to
  read." under the bottle's folder name, or "Bottles' library.yml is too large to read."), and
  the rest of the import goes on. A file picked alone that is too large imports nothing and says
  so. Decision: imports review rounds 2 and 3 (2026-11-24), approved by Nenad.

Sources (Bottles): <https://github.com/bottlesdevs/Bottles> (`bottles/backend/globals.py`,
`backend/managers/library.py`, `backend/managers/playtime.py`, `backend/models/config.py`,
`backend/managers/manager.py`).

## Faugus Launcher (`faugus.rs`)

Checked 2026-11-14 against Faugus Launcher's source (Faugus/faugus-launcher, `main` at 0a77667,
2026-11-10).

- **Where.** `GAMES_JSON` is `$XDG_DATA_HOME/faugus-launcher/games.json`
  (`faugus/path_manager.py`); older versions kept it in `~/.config/faugus-launcher/` and move it on
  start (`_migrate_legacy_paths`). The Flatpak (`io.github.Faugus.faugus-launcher`) sets
  `XDG_DATA_HOME` to its own data folder under `~/.var/app/`. src-tauri looks in all of these
  (`installed/locations.rs`, `faugus`) and only asks for a file when none exists.
- **Shape.** A JSON list of games, each written by `game_to_save_dict` with the `GAME_FIELDS` of
  `faugus/utils.py`: `gameid`, `title`, `path`, `prefix`, `runner`, launch options, `playtime`,
  `hidden`, `category`, `last_played` (ISO date) and more. Moth reads `title` and `playtime`, and
  `path` to recognise a launcher.
- **Play time.** Seconds: the runner adds `int(time.time() - start_time)` to `playtime`
  (`faugus/runner.py`, `_save_progress`), and the launcher shows `seconds // 3600` hours. Older
  files may hold the number as text; both are read.
- **What becomes a game.** Every entry, hidden ones included (Playnite's import keeps hidden games
  too). Store launchers Faugus installs as entries of their own (Battle.net, EA app, Epic, GOG
  Galaxy, Rockstar, Ubisoft Connect, Amazon, Wargaming: `LAUNCHER_EXE_PATHS` in
  `faugus/launcher.py`) are skipped rows, by their program's file name or their title. No statuses.

Sources (Faugus): <https://github.com/Faugus/faugus-launcher> (`faugus/path_manager.py`,
`faugus/utils.py`, `faugus/runner.py`, `faugus/launcher.py`).
