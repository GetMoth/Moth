# Moth frontend

## Styles, components and the gallery (Phase 5a)

- `src/styles/` ports the handoff cascade: `moth-night.css` -> `moth-lamp.css` -> `moth-identity-v18.css`, then `tokens.css` (README 5.2-5.6 values, type scale as `--type-*` shorthands with matching `.t-*` classes, z-layers, radii), `base.css` (body defaults, keyframes, flare, reduced motion) and `components.css`. `index.html` carries `data-style="lamp" data-type="mark"` on `<html>`, as the markup does on its root.
- `moth-night.css` drops the Google Fonts import, the unbundled `arcade`/`grotesk` type sets and the console/marquee/poster/credits/hud layouts, which nothing reaches once `data-style="lamp"` is fixed.
- High contrast is `data-a11y="hc"` on `<html>`; text size is the `--ui-zoom` variable (`zoom` on `html`); reduce motion is `prefers-reduced-motion` or `data-motion="reduce"`. The markup's HC map sits on `:root` under a lamp scope that redefines the same neutrals, and it patches inline colours by attribute selector; here the map is scoped to `[data-style="lamp"][data-a11y="hc"]` and text/divider tokens (`--c-text-2..4`, `--c-hairline`, `--c-divider`) carry it.
- `brand/mark.ts` holds the three mark paths (`MKP`, from the markup) for the placeholder's mark and the later MarkSwarm. `brand/art.ts` ports `art(name)`: since 2026-11-25 `art()` answers CSS gradient layers, not an SVG data URL (see "Cover placeholders without image documents" below); `artSvg` keeps the exact SVG for the share canvas.
- `Glow` carries the pull and the `glowOf` orbit-moth tiers (p >= .45/.6/.8), so `glowStyle` reads `pull` directly.
- `mothPulse` is the README keyframe (ring only), so the live flare's static glow is replaced while it animates, as in the markup.
- `/gallery` exists only in `npm run dev` (dynamic import behind `import.meta.env.DEV`). Add sections in `gallery/fx.tsx` and `gallery/shell.tsx`; `sections.ts` already includes them.

## Effects (Phase 5b)

- `src/fx/` ports the markup's canvas effects (`MothSwarm`, `MarkSwarm`, `SparkBurst`, `CountUp`, `LightLayer`) plus `YearCardFrame`, `RewindAtmosphere` (aurora, chapter backgrounds, cover marquee), `Flare` and the unmounted `FilmGrain`/`BlurredBackdrop`/`LightLayer`. Constants, counts and easing are the markup's. `styles/fx.css` holds the extra keyframe (`mothGrain`) and frame styles and is imported by the components that need it.
- One rAF loop per canvas (`fx/loop.ts`): it runs only while an IntersectionObserver says the canvas is on screen and the tab is visible, sizes with a ResizeObserver, and is cancelled and disconnected on unmount. Drawing is imperative; nothing re-renders per frame (CountUp writes `textContent`, the year card sets CSS variables). DPR caps: 2, bursts 1.5. A missing 2d context (jsdom) makes an effect a no-op.
- `useReducedMotion()` reads `prefers-reduced-motion` live and `data-motion="reduce"` on `<html>` (the future Settings override, and the one reduced-motion switch: the gallery sets it too, the splash timing and the CSS follow it). Swarms, bursts, bokeh and the marquee do not mount; MarkSwarm draws its final frame once; CountUp renders the final value; the foil stops.
- Deviations from the markup, both required by README 6.12/6.13: swarms pause off-screen (the markup's never did), and the markup's swarm still animates under reduced motion while README says it is not mounted (README followed).
- `glowOf`'s `moths` array (CSS-orbit dots) is computed in `moth-core` but the markup hard-codes `hasMoths: false`, so Cover mounts a MothSwarm only for `live` (`liveSwarm` "hero" 44/9/1.6, "tile" 26/9/1.4).
- The year card's pointer-leave resets `--hx` but not `--hy`, as in the markup.

## Shell (Phase 5c)

- `src/shell/` is the app frame. `App` = `DisplayProvider` > `ShellProvider` > `LiveProvider` > `Shell`. Routing is plain state (`screens.ts`, `ShellProvider`; the initial screen comes from `location.hash`); `/gallery` stays a separate DEV-only entry in `main.tsx`. Screens not built yet render `PlaceholderPage`.
- Breakpoints come from the root element's measured width (`useRootWidth`, `layout.ts`), not CSS media queries, because TV mode applies `zoom` and the markup measures the zoomed root ("laptop layout rules then apply"). `--main-max` carries the 1480px / ultrawide cap; `layoutFor(w).twoCol` is there for Tonight's 2000px split.
- One key table (`keymap.ts`, `KEY_TABLE`) drives Ctrl/Cmd+K, `/`, Esc, palette arrows/Enter and the Rewind keys; `dispatchKey` is pure. Esc closes the topmost registered layer in `LAYER_ORDER` (the markup's order, plus the avatar menu first). Screens register a layer with `useLayer(id, open, close)` and Rewind keys with `rewind.setController`.
- Palette commands and Needs-you items are registries (`useCommands`, `useInboxItems`). A registry re-renders consumers only when ids/labels change, so inline arrays are safe; closures are refreshed silently on every set.
- TV mode: `tv.ts` (UA regex, `?tv=1`, `auto|tv|desktop` override, scale, scoring), `DisplayProvider` (sets `data-tv` and `--ui-zoom` on `<html>`; Settings will call `setMode`; nothing is stored), `useSpatialNav`. Spatial nav is off while the palette is open (it owns the arrows).
- Live pill polls `getLiveStatus` every 4s (15s after an error) and ticks the clock locally from `played_secs`. No backend: nothing in the header, a status line on the Tonight placeholder. The pause button needs a `MothApi` pause/resume method; the pill takes `onTogglePause` and hides the button until it is passed.
- The effects seam is `shell/fxSlots.tsx`: `LiveDot` (Flare live/idle), `NotifyBadge` (Flare badge with its pad 10 / n 7 / size .8 swarm; bell, also meant for nav items) and `SplashMark` (MarkSwarm, final frame under reduced motion). The splash reads `useReducedMotion()` for its timing too.
- `useProfile()` in `shell/profile.ts` returns the local profile (name, handle, picture); the avatar shows the picture or the initial and `AvatarMenu` lists the Rust-built `ProfileMenu` items. There is no sign-in.
- Backend events go through the seam: `MothApi.onTrayAction(cb)` and `onLiveChanged(cb)` return an unsubscribe. `tauri.ts` implements them with `listen("tray-action" | "live-changed")`; `unavailable.ts` and the fixture do nothing. `ShellProvider` subscribes if an `ApiContext` exists: `swap`/`log` call `openDialog`, `live-changed` calls `bumpRevision`.
- Phosphor: `vite.config.ts` has a tiny `phosphor-woff2-only` plugin that strips the legacy `.woff/.ttf/.svg` sources from the package CSS, so only the two woff2 files ship.
- Fontsource: `fontsource-woff2-only` does the same for the static `@fontsource/*` faces (Unbounded, Instrument Sans, Geist Mono), whose CSS lists a `.woff` after each `.woff2`. WebKitGTK, WebView2 and Android's WebView all take the woff2, so the woff was never fetched; it only added 33 files plus 6 inlined copies in the startup `vendor` stylesheet (pass nine, size). The `-variable` packages are woff2-only already.

## Phase 5 review fixes

- The palette list keeps its active row in view by setting its own `scrollTop`; `scrollIntoView` also scrolled the page, which opened `/gallery` at the last palette demo.
- Gallery stages hold fixed-position overlays (toast, bulk bar) and need a full-width wrapper, or the stage collapses to zero width. Rows that mix covers and labels use `align="flex-start"` so a wrapped label does not shift its cover.
- Header fit (`layout.ts`): the nav never shrinks or clips (`flex: none`). `layoutFor(w, pill)` measures the header's needs (`headerNeeds`, widths measured in the browser) against the root width minus `--main-pad` (now set per shell from the measured width, so gallery frames match real windows) and, only while the live pill is showing, drops in this order: pill name, Search button, Settings button. At 720px with the pill Search and Settings leave the header (Ctrl K and the avatar menu keep them); this goes one step beyond the order in the review because the nav, heart, bell, avatar and a bare pill alone need about 690px.

## Backend seam and the dev fixture (Phase 6a)

- `MothApi` now carries the live controls, `undo` and the Tonight view with its mutations; every response type is generated (`src/bindings`). A mutation returns `TonightChange` (`view` + `undo` token); `undo(token)` returns nothing, so refetch `getTonightView()` afterwards.
- `detectApi()` is async: Tauri when present, otherwise (only under `import.meta.env.DEV`) `api/fixture.ts`, loaded with a dynamic import so production builds contain none of its sample data and fall back to `unavailableApi`. The fixture is a dev stand-in with no maths of its own: it serves `src/api/fixtures/tonight/*.json`, views generated by `moth_core::tonight_view::build` from one sample input (Sat 26 Sep 2026, 21:14, the handoff's data) by the `fixture_scenes` test in `moth-core` (`cargo test --manifest-path moth-core/Cargo.toml` rewrites them; CI fails if they drift). Scenes: `recording`, `paused`, `idle`, `lanes-1`, `lanes-3`, `lanes-4` (recording, N games at once; `recording` is 2) and `deadline-late` (Pentiment due 3 Oct, coral chip). Pause/resume/stop pick `paused`/`recording`/`idle`; games at once and "any deadline set" pick the lanes or `deadline-late` scene (paused and idle always use their own scene). Up next reorder/add/remove only reorders or filters `up_next.items` and renumbers positions, so the plan, the hero's date and the week do not follow a reorder, by design. Goal, reminder and alert changes flip only `week.goal.hours`, `tile.reminder` and `radar.alert`; pins do nothing. Undo restores the previous model snapshot.

### Adapters per platform (2026-11-24)

| Adapter | `platform` | Used on |
|---|---|---|
| `api/tauri.ts` | `"tauri"` | Linux and Windows desktop, Steam Deck, Android (the Tauri Android shell runs the same frontend and commands) |
| `api/fixture.ts` | `"fixture"` | `npm run dev` without Tauri only; never in a production build |
| `api/unavailable.ts` | `"none"` | a production build opened outside Tauri; every read rejects. Loaded lazily (pass nine) |

`detectApi()` wraps the Tauri and fixture adapters in `shareReads`, so reads several parts ask for at once go out once. TV and consoles have no adapter yet; a new platform adds one file here that implements `MothApi`, and no component changes.

## Tonight (Phase 6b)

- `src/screens/tonight/` is the screen, `styles/tonight.css` its styles. `Shell` routes `tonight` to it and shares the measured `Layout` through `shell/layoutContext.ts` (`useLayout`); `layout.twoCol` (>= 2000px) splits Now/Picks from the rest as in the markup's `tnCols`.
- `useTonightData` owns the view: fetch on mount, refetch every 30s and after every mutation; the newest response wins, so a slow poll cannot overwrite a mutation's view. `mutate(run)` applies the returned view and shows the change's own `toast` with Undo (`api.undo(token)`, then refetch). `useTonightActions` holds the mutation wiring (the toast text comes from `TonightChange.toast`); the clock ticks locally from `played_secs` and the fetch time (`LiveClock`), which is presentation only.
- Copy comes from the view, numbers included: `TextPart[]` for the hero sentence (`mono` marks numbers/dates), `played_label`/`percent_label`, `played_label` of the session, `total_label`, goal `label`, tile `hours_label`, picks `usual_label` (built in `moth-core/src/tonight_view.rs` with `format::fh`/`fhm`). There is no TS number formatting; plan bars and ticks turn the view's 0..1 fractions into CSS percentages.
- Picks and the hero use explicit filter/ring values from the markup (picks: first none, others `brightness(.85) saturate(.9)`, fixed ring); Up next derives its filter from `days_quiet`/`played_hours` as the markup does, not from `glow`. Radar covers use `glow`.
- Up next: HTML5 drag-and-drop (`useQueueDrag`; `toIndex` is the dropped-on card's index), touch Reorder mode (44px row), hover controls only at >= 1180px (README 7.3; the markup shows them whenever the window is not mobile). The play button uses the markup's `.m-reveal` (visible on hover/focus, always on `hover: none`).
- Stubs until Phase 7/10: opening a game, Swap and Log a session show a toast; Open wishlist goes to Library; the notification-permission step before reminders/alerts is not built.
- The handoff screenshots were captured at a ~1250-1280px window (TV shot: 1.25x zoom on 1280), not 1440; wraps such as the plan's controls row match at that width. In DEV the fixture reads `?scene=paused|idle|lanes-1|lanes-3|lanes-4|deadline-late` for the starting scene. The phone hero cover is left-aligned as in `90-phone-tonight.png` (no centring rule). First load shows only the page title until the first response arrives.

## Library fixture (Phase 7a)

`src/api/fixtureLibrary.ts` serves the Library, game cards and dialogs in `npm run dev` without Tauri, from views
generated by moth-core's `fixture_library` test (`fixtures/{library,cards,dialogs}`; `?scene=library-empty` starts
empty). Changes only flip flags on those views (status, Up next, hidden, shelves, pin, finish-by, ownership,
alert); band and facet counts do not follow, and only the six generated games have a card. Labels come from the
generated data, never from TS.

## Library (Phase 7b)

- `src/screens/library/` is the screen, `styles/library.css` its styles. `Library` is mounted by the shell in place of the placeholder; `useLibraryData` fetches `getLibraryView()` (refetch when `useShell().revision` bumps) and `mutate(run)` applies the returned `LibraryChange.library` and shows its `toast` with Undo (`api.undo(token)`, then refetch).
- Filtering, sorting and search are client-side over Rust-provided fields only (`filtering.ts`, pure): a tile is in a status filter when `filter_keys` contains the key, so hidden games (`hidden` only) and wishlist games (`wish` only) stay out of "All" and appear under their own Status entries; shelf/store/genre compare the tile's arrays, Time compares `time_bucket` (skipped under Wishlist, as in the markup); search needs every whitespace-split lower-cased word to be a substring of `search_text`. Sorts compare `ranks[sort]`; the Up next filter orders by `up_next` and Wishlist by `ranks.release`, as the markup does. Facet counts, band, match and empty-state copy come from the view; templates are filled by `{n}` replacement only.
- Selection counts only games still visible, so a bulk action never reaches a game filtered away. Each bulk action and shelf change is one API call and one undo step. Toast text for bulk and shelf changes comes from `LibraryChange.toast` (built in `moth-core/src/toasts.rs`).
- View mode, sort and the filters-open state persist per viewer in `localStorage` (`moth.library.prefs`, try/catch; filters themselves do not persist). Palette commands: Search library, Show or hide library filters, show covers / list.

## Game card and dialogs (Phase 7c)

- The sheet (`src/screens/card/`) and the Swap / Log a session / Add game dialogs (`src/dialogs/`) mount once in `Shell`. Any screen opens them through `useShell()`: `openGame(appid)` (any copy's id) and `openDialog({ kind: "swap" } | { kind: "log"; appid? } | { kind: "add"; query? })`. Both register a `useLayer` (`game`, `swap`, `log`, `add`); the sheet ignores Esc while a dialog is open, and Log time from the card closes the sheet first, as the markup does.
- `revision` / `bumpRevision()` on `ShellApi` is the "data changed" signal. Every card, dialog, Library and Tonight mutation and undo bumps it; the card, Library and Tonight include it in their fetch effects. `useUndoable` (shell) is the one mutation wrapper: run, bump, toast with Undo (`api.undo(token)`, then bump).
- A card change applies the `LibraryChange.card` it returns straight away, then the bump refetches. The toast text is `LibraryChange.toast`, built in Rust from the game's name and labels. `useUndoable` shows `done.toast`; its `message` argument is only a fallback for changes without one (`PlacementChange.summary` is passed as a function).
- Colours that views name by key live in `card/colours.ts` (copy `copy_N`, marks `main/extras/full`, devices, rarity bands, from the markup's `CPC`, `MC`, `DEVC` and band tables). Fractions become CSS widths only. The header status is the markup's dot (`.cd-dot` by status, lit when recording), not `status_icon`, because screenshots 40-48 show the dot.
- The Log dialog adds two rows the markup lacks, `Played on` (device) and `Counts as` (manual / untracked), because `LogSession` carries both and the view supplies the choices. The Add dialog's hit buttons add that wishlist game to the Library directly; the typed name has Add to Library and Add to wishlist.
- Alerts render at the top of the Overview tab (markup), not above the tabs (README order). The Achievements source reads "From Steam" (Rust copy) where the markup lowercases it.
- DEV only: `?card=<appid>&tab=<key>` and `?dialog=swap|log|add` open the sheet or a dialog on load (read in `ShellProvider`/`GameSheet` behind `import.meta.env.DEV`, so they are absent from builds).

## Store hours (Phase 8)

Pending store hours reach the shell as Needs-you items from `shell/usePlacementInbox.ts` (one per
sync, refetched on every `revision`). "Choose the days" opens `dialogs/PlaceHoursDialog.tsx`, which
walks the sync's games one at a time; every label, day name, total and error comes from Rust
(`getPendingPlacements`, `checkPlacement`), so the dialog only holds the rows being edited. The
dev fixture's pending view is generated by `moth_core::placement`'s `write_placement_fixture` test;
its `checkPlacement` only compares sums. When an answer from Notifications (or from the place-hours and unmatched dialogs) fails because
the question is already gone ("That program was already added or ignored.", "That question was already
answered, or the hours changed."), the error is toasted and `bumpRevision` reads every list again, so
the stale item disappears instead of staying clickable (`shell/useAnsweredGoneInbox.test.tsx`).

## Year fixture (Phase 8a)

`api/fixtureYear.ts` serves `fixtures/year/*.json`, written by moth-core's `fixture_year` test from the same sample
world as Tonight and Library (a full 2026 with a 2025 behind it, and a thin two-week history). A query picks the
nearest scene: `window: "month"` is `month`, `chapter: 2` is `chapter-2`, `week: 1` is `week-1`; `?scene=year-thin`
and `?scene=year-empty` start on those. It holds no maths: deleting a session only removes its row, and undo
restores it. Screenshots 30 to 32, 37 and 38 are the `default` and `chapter-2` scenes on their tabs.

## Year (Phase 8a UI)

- `src/screens/year/` is the screen, `styles/year.css` its styles; `Shell` routes `year` to `Year`. `useYearData` holds the `YearQuery` (window, month, chapter, week), refetches on query or `revision` change (newest response wins) and applies the `YearView` a session edit returns; edits go through `useUndoable` (toast + Undo, `bumpRevision`).
- Tabs: all seven since 8b (see "Year (Phase 8b UI)"). The This year / This month segment sits on Overview and Platforms; in the month window it gains earlier/later month buttons driven by `prev_month_available` and the query's `month`.
- The year card reuses `YearCardFrame`, `MothSwarm` (not mounted under reduced motion) and the generated card. The share icon renders only when `identity.can_share`; Play your Rewind toasts until Phase 9. The wall is `yearWall` over the month tops and top three.
- Every chart uses `ChartCard` (key figure | title + note | collapse toggle, open by default); the heat chart follows the same pattern, where the markup gives it a plain heading. All numbers, labels and tips come from Rust. TS only turns 0-1 fractions into CSS percentages or SVG geometry (`geometry.ts`: the running-total path, the clock wedges, whose radii follow the markup's 46 + 2 + 76 * fraction).
- The one-line "how to read" footnotes under each chart are `foot` strings on the Time view (the heat chart's is its `caption`); the last-year sentence is only there when last-year data exists.
- The ordinary "your type" block is not rendered separately: the Year page no longer has titles (they are Rewind chapter 12 only); the card shows the type.
- Sessions: edit, split and move open small dialogs in the Log dialog's style (`SessionDialogs.tsx`; move takes its game list from `getLogSessionView`); delete is immediate with Undo. Merge is picking two or more rows (checkbox in the row's hover tools) and a "Merge N sessions" bar; Rust rejects different games. Add missed time opens the existing Log dialog.
- Untracked play lists `untracked` rows. Each carries its `group`, so the pending row's action button (the view's `action` label, "Choose the days") opens the same `place` dialog the inbox item opens, for that sync, with no lookup; answered rows are info and have no button.
- The running session arrives as a `SessionItem` with `live: true` (counted in the totals, shown as "20:00 – now"); its row has no pick box or edit tools.
- Week columns stack `parts` with the key palette (`data-slot` 0-6 maps to the categorical palette tokens); today is an amber ring, the best day's label violet.

## Year (Phase 8b UI)

- Games, Collection, Platforms and Taste are `GamesTab`, `CollectionTab`, `PlatformsTab` and `TasteTab` in `src/screens/year/` (charts split into `GamesCharts`, `CollectionFlow`, `CollectionShelf`, `PlatformsParts`, `TasteParts`; styles in `styles/year-tabs.css`). The tab bar shows all seven; the This year / This month segment sits on Overview and Platforms.
- Every chart is a `ChartCard` (key figure, title, Rust note, Rust caption as the footnote). TS only maps fractions to CSS or SVG: treemap tiles are absolutely positioned from Rust's 0-1 rects inside a box with `aspect-ratio` set to the layout's `aspect`; span lines, HLTB bars (from the centre line, left when `faster`), flow and era bars, library segments and the length gauges all use the fractions as given.
- A tab whose sections are all `None` shows one generic line (`EMPTY_LINE` in `partsUtil.ts`), because Rust supplies no empty-state text; a partly filled tab just omits the missing sections (`TabBody`).
- Games opens through `openGame`: record cards (disabled without an `appid`), comebacks, treemap tiles, span and HLTB names, covers everywhere. Store cards and the stores bar use the store colour as `--tone`; the top store gets a violet ring.
- The Stores chart also draws the share bar the screenshot shows above the cards; Games, Platforms and Taste charts lead with key figures where the screenshots show plain headings (the spec's ship rule is "every chart leads with its key figure").
- Genre tiles use `flex: share*10 1 260px|150px` with a max width so a short last row does not stretch; the fan hover lift is disabled under reduced motion.

## Covers and sharing (Phase 9)

`coverImage(name, appid)` no longer knows about Steam: it looks the appid up in a map the backend
supplies (`getCoverUrls`, loaded in `main.tsx` before the first render by `api/covers.ts` and
reloaded on the `covers-changed` event; the newest read wins, and a read that wakes the screens but is
overtaken by a quiet one, first run's `covers-progress` reload, still wakes them once). A cached cover is an `art://` address, an uncached Steam
game gets the CDN address from Rust, and anything without an entry shows the generated placeholder.
The map is read when a component renders, so a cover cached mid-session shows on the next render;
the CDN image it replaces looks the same. A canvas that draws covers must call `coverImage` at draw
time, and only `art://` covers keep it untainted, so Save/Copy image should wait for
`getCoverUrls()` to be fresh. The dev fixture builds its map from the Steam appids in the fixture
JSON, all CDN. `saveShareImage(blob, name)` and `copyShareImage(blob)` send the PNG to Rust as
base64; the file path is chosen by the native dialog, never by the page.

First run's Lighting wall (`screens/firstrun/CoverField.tsx` `CoverWall`, `ImportBar.tsx`) is the one place a cover
develops in: the placeholder stays under it until the file loads, once per game. When the address changes afterwards
(the Steam CDN address becomes the stored `art://` file) the picture swaps under the developed cover without hiding it
again. A running fill sends `covers-progress` every 1.5 s; only Lighting follows it (`followCoverProgress` re-reads the
map without waking the other screens, then Lighting re-reads its view), so the wall and the import bar fill as covers
land. `covers-changed` at the end of a fill refreshes the map for every screen and bumps the shell's revision. The wall
is laid out in the page's own pixels: the window size is divided by `--ui-zoom` (TV, larger text), so covers keep
their size and the grid stays centred. A hero (most played game) that arrives after the first 260 covers are placed
trades places with the cover at the hero slot, so it is always drawn. Its sizing, stable slots and the bar's states are
written up in `src-tauri/README.md`, "First run: the screens after the Steam and Name steps".

## Pages that are still loading (`components/PageLoading.tsx`, `fx/MarkProgress.tsx`, 2026-12-04)

Library (desktop and TV), Plan and Stats show `PageLoading` while their view has not arrived, in place of the old
skeleton rows and the one-line "couldn't load" alert. It is the approved "loading design v2":

- `MarkProgress` draws the Moth mark (`brand/mark.ts`) as dots on a canvas in `useMarkPalette()` colours, so it
  follows the theme. With `value` (0 to 1) the dots light from the base up to that share; without it a band of lamp
  light rises through the mark (`band = 1.15 - (t x 0.32 mod 1.5)`, each dot lit by `exp(-((f - band) / 0.2)^2)` over
  a 0.24 base). Five loose moth dots circle it; `dim` is the grey failed mark. Reduced motion (OS or
  `data-motion="reduce"`), the lite effects tier and battery saving draw one still frame and draw again only when
  `value` changes.
- The words are `t()` keys per page: "Loading your library" (plan, stats), after 5 s (`STILL_LOADING_MS`) "Still
  loading" with "A big library can take a minute the first time." (Plan and Stats: "This can take a minute the first
  time."), after 30 s (`REPORT_AFTER_MS`) a Send a report button that opens the ordinary report dialog. The mark is
  150px, 120px on a phone, where the page title is hidden because the phone header already names the page; TV scales
  it up with the shell's `--tv-u`.
- A failed load: the grey mark, "Your library didn't load", the error itself as the fact line (no reassurance line,
  copy guide rule 5), Retry (the page's own reload) and Send a report with the error as the problem. Plan keeps its
  live status line under it and Stats its "Back to this month".
- During an import that this app started (`useSync().scope` set and a `sync-progress` event in hand) the line is
  `SyncProgress.line`, written in Rust (`moth_core::sync::ImportLines` with `first_run::progress_line`, the same words
  as first run's lamp): the games each store has sent so far ("412 games read from Steam"), then the art phase's
  covers ("180 / 412 covers stored"), cut at its numbers so the page sets them apart: the count lit amber (`.ld-num`), a total after it dimmed
  (`.ld-of`, as the lamp's `.fr-lamp-of`). The mark is lit to
  `done / total` outside the library phase; other phases keep the games line. Nothing is estimated and no import
  wording lives in TS.
- Screen readers: no live region wraps the counts. The page is not `aria-busy`; during an import the mark is a
  `progressbar` (name "Loading your library", value text the import line, `aria-valuenow` the percent once there is a
  total), and only the stage label ("Loading your library" to "Still loading") is `aria-live="polite"`. A failed load
  is an `alert`. First run's lamp works the same way: its mark is the progressbar while the import runs (an `img` named
  "Import progress" once it is done or failed), and only its one-line state (`.fr-lamp-line`) is a `status`.
- Dev fixture: `?pageload=stuck` keeps the three page reads waiting, `failed` fails them, and `import` keeps them
  waiting while a Refresh started in the app (palette, Settings) plays a scripted import (`api/fixturePageLoad.ts`).

## Rewind (Phase 9 UI)

- `src/screens/rewind/` is the layer, `styles/rewind.css` its styles. The shell holds `rewindScope` (`openRewind(scope)` / `closeRewind()` on `ShellApi`) and mounts `<Rewind>` at z 85 next to the game sheet; it registers the `rewind` layer (Esc order per README 7.4) and the key controller the key table already had. Entry points: Year card (disabled with `card.rewind.label` when not playable), the month chapter panel in Year Overview (the button shows when the month cell carries `rewind`, an exact `{ year, month, label }` built in `moth-core`; nothing guesses the year), and a Needs-you item per `getRewindNudges()` item (read on start and on `onDayChanged`; Dismiss calls `dismissRewindNudge`). Inbox items gained an optional `sub` line for the nudge text.
- Chapters are whatever Rust sends: one segment, section and counter per playing chapter. Each body kind has a small component in `chapters/` picked by `ChapterContent`'s table; copy and numbers come from the view. TS derives only presentation from it: the figure/remainder split of "97% of your hours on PC" and "10 games added" and the type chapter's lead-in (headline minus the type name). Every fixed word ("hours played", "Scroll to begin", the 00:00-24:00 axis, control labels, the share builder's labels, buttons and toasts) is `RewindView.copy`, and the legend years are `YearOnYear.this_label`/`last_label`. What stays in TS has no `RewindView` to come from: the dialog's "Your Rewind" name and the load-error line while no view exists, and `aria-hidden` structure. The counter reads "3 of 17" as the markup's `n + " of " + RWN` does.
- `useRewindPlayer` owns current/seen/paused, the 120 ms tick (75 ticks = 9 s; manual navigation, scrolling and Watch again reset it; it pauses on the last chapter) and scrolling. Scrolling happens in a layout effect after the reveal commits, because revealing a chapter changes section heights; it is smooth only for one step (a long smooth scroll would outlast the 1.1 s guard against scroll events and move "current" through every chapter on the way) and instant under reduced motion. A chapter's content mounts when first reached (`seen`), so its entrance plays then.
- Reduced motion (`useReducedMotion`): no bursts, swarms, marquee or beams, and CountUp shows the final value. With motion on, CountUp's progress is clamped to 0..1: a first frame stamped before the start (`requestAnimationFrame` passes the frame's start time, which can be earlier than the `performance.now()` read when the count began) shows the start value, never a negative number (round 7). Autoplay itself still runs, as README 6.13 says.
- The share card mounts `MothSwarm` (pad 40, n 14, size 1.5, behind) unless motion is reduced, as the markup's `rwSwarm` does.
- Chapter 2 mounts `BlurredBackdrop` although README 6.10 lists it as not mounted: the markup and screenshot 02 both show it.
- The year Rewind's segment bar follows the markup template: seen and current segments are both lit, only the current one glows; there is no per-segment progress fill.
- Share builder: Look, Shape, Lead (only Rust's leads), Show your covers (disabled when `covers_allowed` is false), then Save image, Copy image, Celebrate, Watch again. No Copy link (Gate 1). `share/theme.ts` holds the looks and shapes as data; `ShareCard` (DOM preview) and `share/canvas.ts` (PNG) both read it.
- The PNG is drawn on a `<canvas>` by `renderShareImage` (injectable loader, canvas factory and font wait, so it is tested without a browser). Fonts: it waits for `document.fonts.ready` and loads each face it draws (Unbounded, Instrument Sans, Geist Mono, Phosphor for the moon). Scale: the card is laid out in the preview's CSS px and scaled to a fixed PNG width, 1080 for Story (1080 x 1920) and Square, 1200 for Wide, so a Story is about 1.5 MB and far under Rust's 20 MB cap. `refreshCovers` runs before drawing so the cover map is fresh.
- Canvas covers: only `art://` (or `art.localhost`) covers are requested, loaded with `crossOrigin="anonymous"`; anything not cached, or an `art://` load that fails, draws the generated `art(name)` placeholder, never a CDN image. `serve_art` answers with `Access-Control-Allow-Origin: *` (see src-tauri/README.md "Cover cache and sharing"), so the cached art stays untainted on the canvas.
- The Share chapter is taller than a viewport (it scrolls within its section); the support nudge row sits under the card.

### Rewind v4 chapters 7-10 (Phase 13b step 4)

Platform and store marks live in one registry, `src/screens/rewind/brands.ts`, drawn by `BrandLogo`. The keys are what moth-core emits (`device_logo` in `devices.rs`, `store_key` in `rewind_view/habits.rs`); `brands.test.ts` lists them, so add a key there when the Rust side gains one. The v21 handoff asks for official marks, but the usage terms for Nintendo, Sony, Microsoft, Valve and Google are unconfirmed. Until Nenad says otherwise the registry uses Phosphor 2.1.1 glyphs that ship with the app (it has no PlayStation, Xbox or Switch glyph) and monograms (PS, X, GOG, E, it), tinted to the README platform colours. Colours come from the registry by logo key, not from the body's `color`. Official SVGs can replace an entry's `mark` once permitted, bundled locally and never loaded from a CDN. The week chart draws the body's circle `scale` as bar height.

### Rewind v4 chapters 6, 11-15 and 17 (Phase 13b step 5)

All their styles are `styles/rewind-c.css` (class prefix `rwc-`), imported next to rewind-a/b. Each chapter follows the v4 language: one lit element (a count, a figure, a cover) with a `MothHost` behind it, `Reveal` entrances, and everything else in a tidy list with no glow and no moths. A `MothHost` takes an optional `rgb` for the moth colour (lavender for Moments, gold for Achievements, teal for Year on year and Titles, cream when `negative`). Moments leads with the count of moments (derived from `items.length`, no new copy) and Achievements with the unlocked number split off the headline. Year on year draws a drop (`negative` / `down`) in cream, never red. All time's bar is one lavender "Before Moth" block (only when the body has `before_label`) then one segment per year with this year lit; the tiles appear only when their data exists. Titles lights the lead's cover (or an icon disc when it has none) and lists at most five more. What's coming up lights the `nearest` entry only, shows "Estimating…" when no length or date exists and its button calls `closeRewind()` then `go("tonight")`. The end card is `DotForm` under an amber halo with the year's covers drifting at -9deg behind it. The old `rw-*` rules for these chapters in `rewind.css` are now unused.

#### DotForm (`fx/DotForm.tsx`)

`<DotForm />` ports `dotForm` from the v21 `moth-fx.js`: moths fly in on curved paths, assemble the Moth mark (or text) on a hex grid top to bottom, idle, and now and then one breaks away, loops and returns; clicking sends all of them out and back. It reuses MarkSwarm's motion (`fx/dotMotion.ts`: launch, place, idle bake, ignite) and sprites (`markSprites.ts`). The canvas is absolutely positioned and fills its parent, so the parent must have a size and `position: relative`; it is measured from layout size (`offsetWidth`), so a scale-in animation on an ancestor does not squash it.

- `gap` (CSS px between dots, default 4) and `inset` (share of the box kept empty around the mark, default 0.08).
- `across`: the most dots across the box; the gap widens to `width / across` when the box is bigger, so a large canvas (TV, desktop) never draws more dots than a small one. The recap's end card uses `gap={2} across={54}`: about 1,000 dots at every size, so the dots stay big enough to read as a logo on a phone. Behind it, `.rwc-end-halo` is a pool of the page's own background colour (`--c-bg`), dark on dark themes and light on light ones, which pushes the cover wall and the aurora back instead of glowing in the logo's own colour. Hello keeps `gap={6} across={72}`, which caps the count but thins it on small screens (about 1,130 dots at 350px, 440 at 220px). The canvas backing store is capped at 1.5x, as on the site, and the settled picture redraws at 10 fps.
- `spec`: the official mark colouring: amber by height (`#ffd08c` at the top to ember at the bottom) with the controller-button points in cream `#fff1d6`, slightly larger and glowing; antennae are not highlighted. Buttons only exist with `spec` and the mark. Without `spec` or `colors` the dots are flat cream.
- `colors`: `#rrggbb` stops lerped by height, or across with `dir="x"`.
- `text` (with `font`, default `600 200px Unbounded`; `lineHeight`; `track`): forms text instead of the mark; it waits for the font to load. `\n` makes lines. The text is fitted to the box.
- `breaks`: how many dots break away per second (default 1.4).
- `label`: the canvas's `aria-label` (default "Moth mark made of moths").
- The mark is drawn from the bundled `brand/mark.ts` paths, the same mark as `site/moth-mark-lit.svg`; there is no `src` prop and nothing is loaded from the network.
- Effects tiers: `lite` and reduced motion (`data-motion="reduce"` or the OS setting) draw the assembled mark once with no loop or observer; `balanced` keeps half the dots (slightly larger) and animates. The loop pauses off-screen and when the tab is hidden. Mount at most one per screen; First run (13c) and TV (13d) reuse it as is.

## Settings, profile, onboarding (Phase 10 UI)

- `src/screens/settings/` is the screen (one small component per section, `Section` is the title-left / content-right grid), `styles/settings.css` its styles. `useSettings` holds the `SettingsView`; every change is `api.setSetting` through `useUndoable` (Rust's toast + Undo; `useUndoable` now accepts a null undo token), then the returned view replaces the old one. Rows render as Rust sends them: `switch` -> `Switch`, `segments` -> `SegmentedControl`, `inert_note` under rows that change nothing yet. The few words with no Rust source (the Steam and code-paste dialogs, the import report's count labels, the Save button next to the display name, the two import kinds "Moth backup (.json)" / "CSV") are TS strings listed in the Phase 10 report.
- Settings Setup card (`settings/SetupCard.tsx`, list from the pure `setupItems.ts`): the top card lists only what is still missing and vanishes when nothing is. Data comes from the loaded `SettingsView` (stores, `key_field.saved`, devices) plus `getSyncStatus` (folder way present and off), `getPermissionView` and `getPricesSetup`; values not loaded yet add no row. Buttons go to a Settings tab through `wantSection` + `shell.go`. The denied-notification banner stays the owner of that case (its Allow button keeps working), so the card asks for notifications only while permission is unasked and the banner is hidden. On a phone the card asks to pair a computer instead of connecting a store, and has no Steam, device or price rows.
- Dialogs shared by several entry points live in `shell/overlays.tsx` (`OverlayProvider`, hook `useOverlays` in `overlayContext.ts`): public page and the notification permission ask, plus onboarding (z 88). The header Support pill, the avatar menu, the Year share icon, the Rewind support nudge and Settings all open them from there. The "Add an IGDB key" and "Type game lengths" dialogs (`dialogs/IgdbKeyDialog.tsx`, `TypeLengthsDialog.tsx`; `openIgdbKey`, `openTypeLengths`) live there too (the IGDB dialog and Settings › Prices & covers › IGDB read and save the key through one hook, `screens/settings/useIgdbKey.ts`; the dialog and Steam's key dialog share the callout, numbered steps and code chip, `.dg-callout`, `.dg-steps`, `.dg-code` in `styles/overlay-dialogs.css`), so a card with no length, Plan's no-length strip (`screens/tonight/NoLength.tsx`) and the lengths notification (`useHltbInbox`) open the same ones. Without a provider the hook is a no-op, so older tests that mount `Shell` alone keep working.
- The Steam key is read once from an uncontrolled input at submit and cleared at once; it is not in React state, a prop or a log, and only `SteamSetup.masked_key` is ever rendered.
- Notification permission is asked in context: `ensureNotifications({ kind, ... })` asks `getPermissionView`, shows the dialog only when `should_ask`, and at most once per session (the Settings banner always asks). The Tonight night bell, the Tonight radar alert and the card bell call it before they turn something on and then carry on whatever the answer; delivery is Rust's concern.
- Display settings: `PrefsProvider` (`shell/prefs.ts`) holds `DisplayPrefs`. `main.tsx` reads `getShellPrefs` before the first render and applies it; Settings pushes every new view's `display` through `setPrefs`. `reduce_motion` -> `data-motion="reduce"`, `high_contrast` -> `data-a11y="hc"`, `lit_by_play: false` -> `data-lit="off"` (CSS in `settings.css` neutralises cover glow), `show_covers: false` -> `coverImage` answers with the generated placeholder (read at render, so the next data refetch shows it), `text_scale` -> `--ui-zoom` (times the TV scale in TV mode), `screen` overrides `DisplayProvider`'s mode.
- Onboarding mounts from `OverlayProvider` when `getShellPrefs().onboarding_done` is false; Replay setup calls `replaySetup` and mounts it again. Step 4 starts `syncLibrary` once when a store is connected and asks for the view with `importing = true` until it finishes. Steam and code-paste connects reuse Settings' dialogs. The weekly-goal stepper moves one hour at a time through `setSetting("weekly_goal")` (the design's step).
- "Change what's shown" on the public page records the target section (`settings/target.ts`) and goes to Settings, which scrolls to it once its view has loaded. Esc closes dialogs through `Dialog`'s focus trap (topmost first); onboarding is not dismissable with Esc.
- `src/testApp.tsx` renders the whole `App` on the dev fixture for these tests; start scenes are the fixture's `?scene=` names.

### Phase 10 UI gap fixes

- **TS holds no product copy for these flows.** Steam and code-paste dialogs (`SteamSetup.dialog`, `StoreRow.code_dialog`, `OnbStore.code_dialog`), the import buttons (`DataSection.import_choices`), import report, export/import/delete toasts and the delete-done screen, the display-name Save label and the avatar menu (`ProfileSection.menu`, read by `ProfileProvider`) are Rust's. What remains in TS: generic aria labels and dialog close labels ("Close", "Lower", "Raise", "Set up Moth", "Moth", "Import summary", "Skipped rows", "Left alone", "Your profile" on the avatar button, "Profile" tablist), the Public page dialog's hidden title, the avatar menu's accent colours per item id, and dev-only fixture literals (`setConnected` labels in `fixtureSettings.ts`, the gallery's menu samples).
- **Settings layout guards (2026-12-04 polish).** A section nested inside another section's box (Help > About > Testing tools) never draws a card of its own: `settings.css` strips background, shadow, border, outline and `::before`/`::after` with five `:not(#_)` steps, so no theme's panel frame, ticks, snow cap, seam or stripe lands on its text. The Profile card keeps 14 px padding (the 2 px row-box padding is too tight for the 52 px picture), and the Devices foot has 10 px under Pair a device. On a phone, Settings rows sit flush in their box, so a detail row (`.st-drow`) is exactly 100 % wide and never wraps (its desktop `+24px` belongs to the desktop row bleed, and the phone row rule would otherwise wrap the chevron onto its own line), and a connected store row (Steam box, GOG row) bleeds 8 px each side with 8 px padding so its brand frame does not touch the tile, the key field or the chevron.
- **Store actions** render from `StoreRow.actions` (Sync icon, Change key, Disconnect / Connect); Disconnect shows Rust's toast and refreshes Settings and the data.
- **Opening a tab from elsewhere.** `go(screen, { tab })` records a request in `ShellProvider`; `Year` reads it with `requestedTab("year")` in its state initialiser (pure, StrictMode-safe) and clears it in an effect. Settings' Review uses `go("year", { tab: "sessions" })`.
- **Declined notification line.** `ensureNotifications` remembers `view.declined_note` after "Not now"; `useUndoable` and Tonight's `mutate` take it with `takeDeclinedNote()` and show it in place of the change's toast (Undo kept), until notifications are allowed.
- **Dialog focus** now lands on the first editable field of a dialog body (Delete's confirm box, the account form) instead of the close button.
- Onboarding step 3 splits the goal into `value` (14h) and `unit` (a week) as in the design.

## Performance (software-rendering pass)

Numbers, method and the ranked diagnosis are in `../docs/PERFORMANCE.md`; this is what the code now does and why.

- **Foil** (`.fx-year-foil`): the 1.5 px ring is a masked box whose `::before` is a 600%-wide gradient sheet moved with `transform` (`will-change: transform` on that layer only), never `background-position`. The old `<html data-covered>` flag and `shell/cover.ts` were removed (round 15): nothing read them. No React state per frame. The Year screen itself unmounts when it is not the active screen.
- **The screen under Rewind** is `display: none` (`.m-shell[data-under-rewind]` hides header, `main`, bottom tabs; `main` is also `inert`) while `rewindScope` is set. It stays mounted, so tab and data state survive; `useUnderlay` restores scroll (tracked by a scroll listener, because reading it after the DOM changes is already clamped) and focus on close.
- **Rewind sections** carry `content-visibility: auto; contain-intrinsic-size: auto 100vh` and `data-near`. `inWindow` (`player.ts`) marks the current chapter +/- 1 near; every CSS animation inside a far section is paused. Content is not unmounted when far: it would replay its entrance animations on return (the `seen` reveal-once rule), and canvases already stop themselves when off screen (`fx/loop.ts`, IntersectionObserver).
- **Compositor traps found by measurement** (Chromium software compositing): a mask on a rotated, animated element is very slow, so the cover marquee masks an un-rotated wrapper and rotates an inner element (`fx-marquee` / `fx-marquee-tilt`); the podium beams are rasterised at half size (`width: 30vw; scale: 2`) with `will-change: transform`; orbs drift by `transform` alone (`mothDrift` no longer scales; `scale: 1.09` is static).
- **Text shine** (`mothShine` on `background-clip: text`) is kept in `full`, where it only runs for the near chapters; `balanced`/`lite` drop it. The start flash (`IgniteFlash`, `useIgnite`, `mothIgnite`, `lampOn` and the cover's `data-lamp-on`) was removed on 2026-12-10 by Nenad's decision: pressing Play starts the game with no flash. The recording cover's glow and swarm are a separate effect and stay. `mothPulse` (flare) and the progress-bar sheen (`mothSheen`) now animate `opacity`/`transform` of a pseudo-element/wide strip.
- **MarkSwarm** (`fx/MarkSwarm.tsx`, `markSprites.ts`): dots and glows are pre-rendered sprites (24 colour buckets) drawn with `drawImage` + `globalAlpha`, snapped to device pixels. After assembly (`settleAt`) it bakes the mark into a bitmap and runs at 15 fps: blit, ignited moths (lifted out of the bitmap with `destination-out` while away; buttons are never ignited) and one dot in six twinkling. `SparkBurst` uses one glow sprite per colour.
- **`data-perf`** (`full` default, set in `index.html`; `fx/perf.ts`: `perfTier()`, `usePerfTier()`, `TIER_BURST`, `TIER_POINTS`). `data-motion="reduce"` is always read first. `balanced`: aurora static, one marquee row, no text shine, bursts x0.6, swarms at half points. `lite`: also no marquee, beams, floats, ring spins, sweeps, flare pulse or sheen; Year foil still; MarkSwarm draws its final frame only; MothSwarm draws one frame; bursts x0.3. Only the CSS/fx side exists; the Settings control and the auto governor are not built.

## Performance (responsiveness pass)

Numbers in `../docs/PERFORMANCE.md` ("Pass 2"). `shell/viewCache.ts` keeps the last view per screen so tabs and cards draw at once and refetch behind. It is cleared on every `onDataChanged` and on delete-all; a per-API floor makes a prefetch that started before the clear (or before a newer remember) drop its result, and a settling request frees only its own in-flight slot. `shell/lazyLoad.ts` / `Deferred.tsx` load screens, dialogs, the card, Rewind and Onboarding from their own chunks (preloaded one per idle slice; fallback only after 150 ms; tests call `preloadAll()` in `beforeAll`); `vite.config.ts` groups `vendor` and `core` chunks so the entry does not import a chain of tiny shared files. `components/CoverArt.tsx` draws covers as lazy async `<img>` and the placeholder only when there is no cover; the Library mounts 48 tiles then 32 per idle slice (`useProgressive`). DEV only: `?latency=20` delays fixture calls, `?games=200` pads the Library.

### Cover placeholders without image documents (2026-11-25)

Nenad's decision: the generated placeholder is drawn only when a game has no cover address or its file failed to load, and it is plain CSS. Numbers in `../docs/PERFORMANCE.md` ("Cover placeholders").

- **`art(name, palette)`** (`brand/art.ts`, `artLayers`) answers CSS background layers built from gradients only: the same four styles, colours and shapes as the old SVG (style 0's radial wash, lamp glow, faint grid and bottom band; style 1's split with its light seam; style 2's rings; style 3's stripes and disc). No data URL, so Chromium builds no SVG document per cover. Palette values go into inline CSS, so `artColour` lets only plain colours through (a theme pack is data). `flatArt(palette)` is the TV tile colour. `artSvg` stays for the Rewind share canvas, which needs an image.
- **Lettering**: `CoverArt` draws the name (and style 2's initials, style 1's "No cover yet", style 0's mark as inline SVG in the page) as text in `.m-cover-ph` over the layers, placed in container units as the old drawing placed them. CSS-background covers (`coverImage()` callers, mostly 24-48 px thumbs) show the layers without lettering. `artStyle` can be negative for long names (a signed shift, unchanged); every value but 0, 1 and 2 draws as style 3, as before.
- **While a cover loads, only the base colour shows.** `CoverArt` already did this. `coverImage()` now answers `url("cover"), var(--moth-cover-N, none)`: one `Image` probe per address (the browser shares the request with the background when it succeeds), and the custom property stays unset until the probe or a `CoverArt` `<img>` reports a failure (`coverFailed`); then it is set on `<html>` (once per frame for every failure together) and later answers are the placeholder itself. A failed address is remembered for the session. A cover that fails is requested twice (probe and background), which only costs a failing local read or an offline CDN miss.
- Tonight's hero (`NowCard`), picks and Up next (`CoverButton`) hold a `CoverArt` layer instead of a background, so they get the lettering and the `<img>` path; `.tn-cover` and `.tn-hero-btn` clip it (`overflow: hidden`).

## Controller and TV mode (13d overview)

**What is gated how.** Everything below is inert unless the display is TV mode (`useDisplay().tv`: a TV user agent, `?tv=1`, Settings Screen = TV, or a Steam Deck, which `get_platform_hints` reports). The gate is one of three things, never a mix: a hook that returns nothing outside TV mode (`usePadAction`, `usePadTabs`, `useFocusMemory`, `useStops`, `useChartStop`, `useComingBack`, `holdDialogLayer` in `Dialog`), a component swap (`TvTopBar` for `Header`, `TvLibrary` for the Library, `TvCard` for the card, `ChoiceSelect` renders a button and `ListChoice` instead of a `<select>`, `LogDialogTv`), or CSS under `html[data-tv="1"]` (`tv.css`, `tv-floor.css`, `tv-*.css`). On the desktop the DOM is the old one: step 8 compared Tonight, Library, Year, the card and the Log dialog at 1440x900 against the commit before step 1 (tag-for-tag identical apart from generated ids and the inbox count that Phases 14-15 changed) and a test (`pad/Step8.test.tsx`) asserts that none of the TV elements, classes or attributes exist on any main screen.

```
Gamepad API -> PadSource -> usePadLoop (rAF, only while the window has focus)
            -> padState (pure: edges, repeat, hold, stick) -> PadEvent
            -> PadProvider (data-input, glyph set, connected)
            -> dispatchPad / PAD_TABLE  (padlost > Rewind > first run > palette > generic)
                  |-> KeyCtx (the same object the keyboard uses): layers, Esc, page and tab changes
                  |-> padBinds: named actions a page took (pad-x, pad-y, pad-menu, back, ...)
                  |-> DOM: moveFocus (cone rule), a real click, a real Escape keydown
pages -> usePrompts(key, prompts, rank) -> PromptRegistry -> PromptBar
layers (dialogs, card, inbox, palette, Rewind, first run) -> topLayer -> promptsFor(screenForLayer)
```

Layers: a layered dialog has its own id in `LAYER_ORDER`; every other `Dialog` shows up as the one generic `dialog` layer while it is open (TV mode only), so page controls stop answering behind it and the prompt bar shows Choose / Move / Cancel instead of the page's buttons.

The full mapping table, glyph rules and the Steam Input guidance are in "Controller input (13d)" below. Known gaps: no QR code or short link for store sign-in (stores that need a browser say "Connect stores on your computer"), no phone step or pairing, no right-trackpad A to Z strip, chart micro labels (heat map weeks, axis ticks, day cells) and the Rewind progress segments stay under 24 px / 64 px by design (the chart stops are read out in a line under the chart; the segments are mouse-only), the Library search keeps the top bar out of reach until B closes it, and opening Settings from the top bar leaves focus on the gear (the first Down lands in the open group, Left reaches the group list). Open risks that need a real device: the Gamepad API inside WebKitGTK (T1), Steam Input templates (T1, T6), frame time of the effects on a Deck (T7, T14).

## Controller input (13d)

Step 1 of Phase 13d: the pad core in `src/pad/`. Everything is inert unless the display is TV mode (`useDisplay().tv`, which a Steam Deck now implies), so desktop mouse and keyboard behaviour does not change.

### Architecture

```
PadSource (browser Gamepad API)  ->  usePadLoop (rAF)  ->  padState (pure)  ->  PadEvent
PadEvent  ->  PadProvider  ->  dispatchPad (PAD_TABLE, like KEY_TABLE)  ->  KeyCtx / DOM
```

- `padSource.ts`: the transport seam. `read()` returns snapshots of the connected pads, `watch()` reports how many are connected. The webview's `navigator.getGamepads()` is the only source now; a Rust event source (gilrs) would implement the same interface and be passed to `PadProvider`.
- `usePadLoop.ts`: one rAF loop from the first connected pad to the last disconnect. It reads the pad only while `document.hasFocus()` and the page is visible, so Moth never takes input meant for a game. On coming back to the foreground it forgets what was held (`resync`), so a button held in the game is silent until released.
- `padState.ts`: pure. Snapshots plus a timestamp in, `PadEvent`s out. Buttons are the standard-mapping indices; pads whose `mapping` is not `"standard"` are ignored (T1 below tells you what the device reports).
- `padActions.ts`: the pad-event to action table. Precedence, first match wins: Rewind (when it is the top layer), first run (when no dialog is over it), the command palette, then the generic rows. It reads and calls the same `KeyCtx` the keyboard uses; `ShellProvider` supplies it (`keyCtx()`), plus `tvTabs.register(handler)` and `padBinds.register(action, handler)` for pages. Newest registration answers first; return `false` to fall through.
- `PadProvider.tsx` / `padContext.ts`: `{ connected, glyphs, lastInput, active }`, and `data-input="pad|pointer"` on `<html>`.
- `identify.ts`: which glyph set to show.

### Mapping implemented

Logical names are the Xbox positions: A bottom, B right, X left, Y top.

| Input | Action |
|---|---|
| D-pad, left stick | `moveFocus` inside the newest `[role=dialog]`, else `.m-shell`. Repeats after 400 ms, then every 110 ms, then every 70 ms after 8 repeats. Stick: press at 0.55, release at 0.35, dominant axis. In a text box left/right leave the box (a pad cannot move a caret) |
| A | `activeElement.click()` (a real click, not a keydown). First run: Primary unless a button is focused. Rewind: select unless a button is focused. Palette: run |
| B | A real, capture-phase `Escape` keydown on the focused element: the focus trap closes its dialog, otherwise the key map's `escape` closes the top layer. A page `back` handler (`padBinds`) goes first when no layer is open. Nothing on Tonight; never quits Moth. First run: back. Rewind: closes it |
| X short | On release if held under 450 ms: named action `pad-x`. First run: swap. Rewind: pause |
| X hold | Once at 450 ms: `pad-x-hold` |
| Y | `pad-y` |
| LB / RB | Previous / next of Tonight, Library, Year (does not wrap; inert elsewhere). Rewind: previous / next chapter. First run: back / next |
| LT / RT | `tvTabs` handler, -1 / +1, repeating every 250 ms. Rewind: jump back / forward five chapters |
| Right stick | Scrolls the dialog body, else `.m-main`, else the page, in proportion to the push and the frame time (dead zone 0.15) |
| Menu | `pad-menu` if a page or dialog bound it, else the command palette; closes the palette when it is open |
| View | `pad-view` if bound (the Undo-while-a-toast-shows step), else toggles the Needs-you inbox; closes it when it is on top |

A, B, Y, LB, RB, Menu and View never repeat. A button held when any layer registers (`layers.onRegister`) is swallowed until released, release included.

Named actions (`back`, `pad-menu`, `pad-view`, `pad-x`, `pad-x-hold`, `pad-y`, and `pad-up`/`pad-down`/`pad-left`/`pad-right`, which a page takes before the D-pad moves focus, as Move mode does) do nothing until a page or a later step registers a handler.

### Glyphs and the Nintendo swap

`identify(padId, pref, deck)` reads the vendor from `gamepad.id` (`Vendor: 045e` Chrome style or `045e-028e-` Firefox style): 045e Xbox, 054c PlayStation, 057e Switch, 28de Deck; unknown ids are Xbox, or Deck on a Deck. Steam wraps every pad as an Xbox 360 pad (045e/028e), so on a Deck that id shows Deck glyphs. The `button_prompts` pref (`auto`, `xbox`, `playstation`, `deck`, `switch`) overrides all of it.

Nintendo puts its confirm label A on the right-hand button. For the Switch glyph set (chosen by id or by pref) `padState` swaps the two bottom/right buttons: standard index 1 (right) becomes confirm `a`, index 0 (bottom) becomes back `b`. X and Y stay on the left and top positions and `LABELS.switch` shows them as Y and X, as printed on the pad. The swap follows the glyph set, not the id, so the label on screen always matches the button that does the thing. Pairing a 057e pad with the `xbox` pref gives Xbox labels and bottom-is-confirm.

### Mixed input

`data-input="pad"` on any pad event, `"pointer"` on a real pointer move (movement not zero, ignored for 150 ms after a pad press, because the page scrolling under a still mouse fires moves) or on a keydown the pad layer did not dispatch itself. The next pad press after pointer input refocuses the element that last had focus (or the newest dialog's first control, or `[data-pad-start]`, or the first control on the page) and does nothing else. The TV focus ring in `shell.css` shows only under `[data-tv][data-input="pad"]`; outside TV mode `:focus-visible` is as before. Keyboard in TV mode hides the ring too: Steam Input's Desktop Configuration sends real key events, so a pad set up that way reads as keyboard.

### Steam Input guidance

Add Moth as a non-Steam game shortcut and give it the Gamepad template, which presents an XInput pad (Xbox 360 ids), so everything above applies. Alternatively the Desktop Configuration turns the pad into keyboard and mouse: then Enter and Escape and the arrow keys apply and the pad layer sees nothing. Do not choose the WASD template; it maps the sticks to keys and the D-pad to arrows, so there are no pad events and no prompts.

### Deck and scale

`get_platform_hints` (`SteamDeck=1`, `SteamGamepadUI=1`, board vendor Valve, battery from `/sys/class/power_supply`; any failure answers "no"). A Deck is a TV-mode device at the 1280x800 layout, 0.75 of the TV layout (24 px becomes 18 px): `tvScale(1280, 1, true)` is 1.125 and grows with width (TV is unchanged: 1.5 at 1920, floor 1.25).

### Prompt bar, top bar and ring (step 2)

- `pad/glyphs.tsx`: `<PadGlyph button set size outline />`, neutral light pills in every set as the v21 frames draw them (amber stays "now"). PlayStation draws face buttons as plain SVG shapes; Switch uses its own labels (`LABELS`); Menu and View are Phosphor icons (`+` and `-` on Switch). No brand artwork. The frame shows no L4/R4 labels for the Deck, so there are none.
- `pad/prompts.ts` (pure): `promptsFor(screen, state)` is what the controller does today (the `NOW` table). Pages call `usePrompts(key, prompts, rank)`; layers (dialogs, game card, inbox, palette, Rewind) are picked up from `ShellApi.topLayer` without registering, and a layer that wants its own list registers at `LAYER_RANK` or above.
- `pad/PromptBar.tsx`: drawn only in TV mode while `lastInput` is `pad`; the glyph set is the pad context's. The frame's bar leaves 96 px at the sides and 54 px at the bottom (Deck 48 and 40); `.m-main` reserves that height.
- `shell/TvTopBar.tsx` replaces `Header` in TV mode. The Deck drops the clock, wordmark and live-pill name to fit 1280 px.
- `styles/tv.css`: `--tv-u` is one TV pixel (`1px * --tv-k / --ui-zoom`, `--tv-k` 0.75 on a Deck, set by `html[data-deck]`), so `calc(24 * var(--tv-u))` draws 24 px on a TV and 18 on a Deck. Targets use `--tv-target` (64 px, 57 on a Deck). The ring is the README's, replacing the outline from step 1.
- Settings, Display: a Button prompts row (Auto, Xbox, PlayStation, Steam Deck, Switch) from `moth-core` settings_view; the preference also appears in the problem-report Display line.

### Focus memory and Tonight on the pad (step 3)

- `shell/focusMemory.ts`: `useFocusMemory(pageKey)` returns the ref for a page's root. Focus stops carry `data-focus-key` (`focusKey(slot, appid, part)`, e.g. `up:570`, `hero:570:pause`: never a DOM index); the page start target carries `data-pad-start` (`"group"` when the other stops in its slot should hand focus to it as they leave). It restores the remembered stop (or the start target) when the page mounts, unless something already has focus or a dialog is open; it records the focused key and the ordered keys on the page at `focusin`; a MutationObserver on the root (and on `body`, for dialogs closing) puts focus back on the same key when a re-render dropped it, or moves it to `neighbourKey` (nearest recorded neighbour, same row first, the one after before the one before) when the stop is gone. Focus is by key, so a data refresh never moves it. Inert outside TV mode and while the last input was the pointer. `useFocusTrap` still restores a dialog's `previous` element; this code only acts when nothing is focused.
- `data-pad-skip` (on the element or an ancestor) takes a control out of D-pad movement while the mouse can still use it: the time chips (LT and RT change them), pick covers (Play is the stop), Up next's hover, reorder and play overlays and its Reorder button (Move mode replaces them). `pad/useStops.ts` puts the attributes on in TV mode only, so the desktop DOM is unchanged.
- `pad/usePadAction.ts`: `usePadAction(action, handler, { enabled, overLayers })` and `usePadTabs(handler)` register page handlers that are inert in a layer (dialog, sheet, menu) and outside TV mode. `pad/useUndoOnView.ts` makes View press Undo while a toast carrying one shows (`ToastUndoContext`), else the inbox as before.
- Tonight: the hero's Start (idle) or Pause (recording or paused) is the start target; the pick Play buttons and Up next covers are the other stops (a first pick is the start when there is no hero game). Recording order is Stop and save, Pause, Not this game?, so Pause starts focused, a stray A pauses, left reaches Stop and save and right opens Swap. When Stop and save (or Start) replaces its siblings the buttons are keyed, so React does not reuse the focused node as a different action.
- A on a pick plays it, A on an Up next cover plays it when the pad pressed it (`data-input="pad"`) and opens the card for a mouse click. Play launches the game on TV and with a pad too (no `launch` flag is sent).
- LT and RT on Tonight step the time chips without moving focus. X on a pick or the hero game adds or removes it (undo toast); X on an Up next cover opens `TvQueueMenu` (Move earlier, Move later, Move with the D-pad, Remove: the same undoable calls as the hover controls). Holding X on a queued cover, or Move with the D-pad, starts Move mode (`useMoveMode`): left and right carry the cover the way they point, so in right-to-left Left carries it later (nothing is saved), up, down, X and Y are swallowed, A drops it (one `queueMove`; the dropped order stays on screen until the save answers) and B restores the old order. Y opens Log missed time with the game under focus (the TV dialog is step 5).
- Prompts (`pad/tonightPrompts.ts`, `pad/useFocusedStop.ts`): the Tonight bar follows the focused stop's slot and part, never the page state alone, so A on the bar is what A does there. Hero: A names the button (Play, Log a session, Pause or Resume, Stop and save, Not this game?, Remove session), X Up next, Y Log missed time, RB Library, plus LT Less time and RT More time unless the session is live (v24 scene 1d draws four). Pick: A Play (also while recording), X Up next, Y, LT, RT, RB. Up next cover: A Play, X Move or remove, Y, RB. The time chips: A Select, Y, LT, RT, RB. Anywhere else (top bar, a panel, the Plan stepper): A Select, Y, RB, with no LT or RT because the chips are not in reach. X reads "Remove from Up next" when the focused game is already queued. While a toast shows, the registry (`promptList`) drops RB, LB, Y, RT, LT in that order, never the patch, so a bar of six or fewer does not grow past six. Move mode: D-pad Move, A Drop, B Cancel. At most six buttons; Menu (Commands) and View (Needs you) are left off as v24 does and still work (View appears when a banner or toast gives it a job). Hold X on the live hero still removes the session; the Remove session button is the visible way.
- D-pad (`pad/rowNav.ts`, `screens/tonight/useTonightNav.ts`): the hero buttons, the picks, Up next's own buttons and the covers are rows. Left and right stay in the row and stop at its ends. Up and down go to the neighbouring row's stop whose centre is nearest the column the press started from, and the column is remembered while only up and down are pressed, so Pause, down, up is Pause again. A row that wraps or stacks (the hero buttons on two lines on the Deck, the picks in one column on the Deck and TV) is walked line by line first: up and down step to the nearest stop on its next line and leave the row only from its first or last line, so every stop has a way in. Down from the picks goes straight to the covers; Up from the covers visits Up next's header buttons, Down from the header lands on the first cover; The time chips are the top row (`chips`, found by their group label, `TIME_CHIPS` in `pad/focusedStop.ts`): Up from the hero reaches them, Left and Right step focus along them (A picks one; LT and RT still change the choice without moving focus), Down goes back to the hero. Up from the chips and Down from the covers fall through to the default spatial move (top bar, panels). Left and Right from any other stop on the page (the Plan stepper, a Week tile) move only to a neighbour inside `.tn`; with none they do nothing, so the press never leaves for the top bar. Move earlier and Move later on Up next and the timeline use `aria-disabled` with a no-op click at the first and last place (`moveProps`), so focus stays on the button; `.btn` has no `[aria-disabled]` style yet, so the dimming is missing there until the stylesheet adds one.
- The idle hero game is left out of the TV picks (`Picks` `without`): its Start is the first stop already, as in v24 scene 1c.
- Deviations from the frames: Tonight keeps the desktop layout (hero, then picks, then Up next), so the way to the other picks is down then right, not right alone; the hero has no Details button (its cover is not a stop); the Move menu has a fourth row, Move with the D-pad, because Move mode needs an entry that a pad can find; the View prompt does not turn into Undo while a toast shows.

### Library on the pad (step 4)

- **D-pad geometry** (`shell/tv.ts` `pickNext`): a candidate counts only inside a 50 degree cone of the direction (`CONE`, tan 50) or when it shares the mover's row or column (so a wide bar below is still reachable). Nothing in the cone means no move: a press at the end of a row stays put instead of jumping to something far off to one side. Only TV mode uses it (`useSpatialNav` and the pad both call `moveFocus` under `display.tv`).
- **Shelves** (`moth-core/src/library_shelves.rs`, command `get_library_shelves`, `MothApi.getLibraryShelves`): pure, built from the tiles `library_view::build` made (so the counted games, wording and sort ranks are the Library's own). Order: Playing, Up next, Installed, the person's own shelves in creation order, Recently played (played hours above zero, by `ranks.recent`), Not started; empty shelves are left out; a shelf draws `SHELF_CAP` (12) covers and a "See all N" stop, whose `filter` says what the grid should show (a status key, an own shelf, or the recent sort). The All games grid is not in this payload: it is the Library's own filtered and sorted tile list (`visibleTiles`), A to Z by default on a TV. The fixture's shelves are the generated scene; Up next changes only update the place numbers on covers.
- **Navigation** (`screens/library/shelfNav.ts`, `useShelfPad.ts`): pure functions over the focus keys found in the document (`[data-nav-row]` rows, `data-columns` on the grid), never layout, so they are testable and the keyboard arrows take the same path as the pad. Focus sits in the second slot (`rowStart`); the row scrolls itself to that offset on `focusin`. Up and down land on the same slot counted from where the target shelf is scrolled to; LT and RT jump a shelf (`shelfJump`) or, in the grid, a page of three rows (`pageJump`), handing over to the shelf above at the top. Pressing up from the first shelf falls through to spatial movement (the bar above). Keys are `lib:<appid>:<shelf>` (`lib:<appid>:all` in the grid, `lib:seeall:<shelf>`), so a game on several shelves has one stop on each and focus memory returns to the right one.
- **Pad actions** (`TvLibrary.tsx`): A opens the card (select mode: ticks); the card focuses Play when it opens in TV mode (`CardActionBar`), and B returns to the cover through the dialog focus trap. X toggles Up next with the undo toast (select mode: ticks), hold X starts select mode, Y opens search from the shelves and the filters panel from the grid, B steps back (leave select mode, close search, clear filters, grid to shelves). A text query or any filter shows only the All games grid with the filter chips.
- **Keyboard** (`pad/Keyboard.tsx`, `keyboardLayout.ts`, `useKeyboardFor.ts`): a reusable `<Keyboard value onChange onSubmit onClose>`; A types, X deletes, Y spaces, Menu is Show results, B closes. It remembers its last key. `useKeyboardFor(inputRef)` drives any ordinary controlled input through its own `onChange` (native value setter plus an `input` event), so the Add game dialog, shelf names or the first-run handle can use it later; give such a field `inputMode="none"`. In a dialog pass `inLayer` so its buttons answer over the layer. On a Steam Deck the system keyboard (Steam + X) works in the same field; nothing to code.
- **Filters panel** (`TvFilters.tsx`): the desktop `FiltersPanel` in a right-hand dialog (layer `filters`) with a scrim; every facet is still a real checkbox or radio (CSS makes the rows 64 px, 57 on a Deck, and draws the ring on the row). Opens on the last ticked box; A ticks, X clears, B closes. The panel's "new shelf" text box opens the on-screen keyboard on a pad (`PlainInput`).
- **Select mode and bulk bar**: mode is a non-empty selection, so unticking the last cover leaves it. Down past the last row focuses the bar, up returns to the last cover; Add to shelf is a short list dialog on TV (`TvShelfPicker`) instead of a select. "Set status" is a `PopMenu` with all six states (Finished still asks "When did you finish?"); each other state is a `BulkAction` of its own, which clears the old status. Tiles and list rows carry the same menu on their status dot (`QuickStatus`), so a change is two clicks without opening the card; wishlist, hidden and not-game tiles have no status to pick.
- Deviations from the frames: no A to Z strip stepping on the pad (the right-trackpad version is cut; the strip shows the focused cover's letter and a tap or click jumps, LT and RT page the grid); "See all" is an extra last stop on a long shelf; Y does search on the shelves and filters in the grid (the frames' one "Filters and search" button); the header on the shelves keeps Search and Filters buttons for touch and mouse.

### Game card and pickers on the pad (step 5)

- **`pad/ListChoice.tsx`** replaces a native select on a pad: a short list in a dialog (layer `choice`, the top layer), the current value marked and focused on open, up and down move (`useLineNav`, in DOM order, stopping at the ends), A picks and closes, B closes, Menu is swallowed so the command list never opens over it, and the dialog focus trap puts focus back on the opener. Rows are 76 px (a row can carry an icon and a hint, which the status list uses). `components/Input.tsx` has `ChoiceSelect`: the native `<select>` with exactly the old DOM on the desktop, and in TV mode a button (`.pad-select`) that opens a `ListChoice` and answers `onChange` with `{ target: { value } }`, so the call sites did not change. `Select` is built on it; the four raw selects (Settings emulator rows, How it starts, Remote Play) now use `ChoiceSelect` too. `useFocusTrap` reads its opener while rendering, because a child with `autoFocus` (the Remove dialog's Cancel) took focus before the effect ran and the opener was lost.
- **`pad/DayRow.tsx`** is the last seven days (from `LogSessionView.days`, today first; chips show Today / weekday and the date) plus an Earlier chip that opens a list of Monday-first weeks and then that week's days; left and right move along the row (`useLineNav` on `[data-line-item]`), A picks. **`pad/FinishByChips.tsx`** is This week, Next week, In 2 weeks, In a month (each shows its date) and "Pick a week..." (twelve weeks, each valued by the Sunday it ends on). **`pad/NumberStepper.tsx`** is a minus, the value and a plus; a press steps, a held pointer repeats after 400 ms every 110 ms and goes four times faster after six repeats (`pad/stepHold.ts`), the buttons use `aria-disabled` at the bounds so focus is never dropped. A held A never repeats on the pad (the pad layer never repeats A), so on a pad one A is one step. `pad/DateTimeStepper.tsx` is two steppers (day, and time in 15 minute steps) for the datetime fields. `pad/ChipRow.tsx` is a radio group of large chips (Game, Where). The date arithmetic is `pad/dates.ts`: pure, every date an argument (`localToday()` is the one impure call, made by the page).
- **Full-screen game card** (`screens/card/TvCard.tsx`, `SideSheet full`, `styles/tv-card.css`; Phase 17 step 6, frame 2b): in TV mode the sheet fills the screen with a Back button and two columns. Left (sticky): the 300 px cover with the moth swarm behind it, the status chip (the same `StatusControl`, which opens a `ListChoice` on a pad), the name, meta and copies. Right: the action row (Play 80 px, Up next, Log missed time, `···`; "Finished before Moth" as a row under it), the alert strip, the tabs Overview, Sessions and Details (60 px track, radius 18; achievements are folded into the Overview and the section is absent when the game has none), then the tab's pane. The Overview is the desktop's own `OverviewTab` (stats at 64 px, amber bar, estimate sentence, plan, where hours come from, achievements), so desktop and TV read the same view data; the TV only restyles it (`.tvcard-main`). Focus starts on Play (`data-pad-start`); Right walks the action row, Down reaches the tabs (the D-pad is geometric, so the row and the tabs are a row and the line under it; frame 2b's note says "Down moves through Up next, Log time, `···`", which cannot hold for a horizontal row, so this is the reading used). A pad handler pair answers while the card is the top layer only (`keyCtx().topLayer === "game"`): X toggles Up next, Y opens the status list (it focuses the status chip and presses it, so B returns focus to the chip), LB and RB (and still LT and RT) step the sections through `usePadTabs`, and the pad table has `card-tab-prev` and `card-tab-next` for LB and RB over the card (elsewhere they change page). Log missed time is the action-row button, no longer Y. B closes through the focus trap and focus goes back to the cover. The status list is Playing, Finished, Set aside, Endless, Dropped (Never played only while it applies); Finished still asks "When did you finish?". Finish by in the Overview is the week chips. Hide from library keeps its confirm dialog. All text on the card is 24 TV px or more (`tv/tvCss.test.ts` reads the stylesheet).
- **Moths on the TV (Phase 17 step 6)** (`tv/swarm.tsx`, `tv/swarmSpec.ts`): the static dot layers of the handoff became the existing `MothSwarm` canvas, drawn behind the one lit element with the frame's numbers (`TV_SWARM`: 14 moths, size 2, pad 70; `TV_SWARM_RECORDING`: 16). It is on the game card's cover (`Cover tvSwarm`) and Tonight's hero cover in TV mode (`NowCard`). Nothing new decides when it is off: `MothSwarm` already draws nothing under reduced motion (`data-motion="reduce"` or the OS setting) and on battery (`data-power="battery"`, Deck on its battery with Effects on Auto, `fx/battery.ts`); the CSS glow (`m-cover-pool`, ring) stays. Not done: Year's lit year card (agent A's screens) and Tonight's cold-start picks, which are 84 px covers and not the frame's 240 px hero.
- **Logos on the TV (Phase 17 step 6)** (`tv/logos.tsx`, `tv/logoSizes.ts`, `BrandLogo` takes CSS lengths for `size` and `tile`): `TV_LOGO` holds the edges in TV pixels: header 40 px tile and 24 px mark (the Library header shows one tile per store, in the logo order, instead of "From GOG, Local and Steam."; the sentence is the group's `aria-label`), row 36 px tile and 22 px mark (the card's session rows, the Where legend and the Log missed time "Where" chips), sign-in 84 px tile and 48 px mark. Store sign-in on a TV: a store that needs a browser shows "Connect stores on your computer" and a "Finish on your computer" button that opens `tv/StoreSignInDialog.tsx` (frame 1t without the QR code and short link: no server yet); "I've finished" runs the same refresh the old "I've connected" button ran. The handoff's markup draws the Log chips' mark bare at 26 px while ALIGNMENT 1.3 says 36 px tile and 22 px mark; the 36/22 reading was used.
- **TV buttons**: `[data-tv] .btn` is radius 18 and at least `--tv-target` high; the primary is 76 and the card's action row 80 (`html[data-tv] ... .btn.btn-icon` is written with that specificity because `tv-floor.css` sets `height: auto` on `.btn.btn-sm.btn-icon`). A selection is the neutral fill and ring from `--sel-*` (never amber); the cream focus ring is its own rule on top, so a selected and focused chip shows both (`tv/tvCss.test.ts`).
- **Log missed time** (`dialogs/LogDialogTv.tsx`, frame 1n, Deck 1z): no text field, no calendar. Game as chips (the opening game, three more, "More..." opens the full list), Day as the `DayRow`, How long as a stepper in 15 minute steps (the frame says "15 minutes a press, hold to go faster") with focus starting on plus, Where as chips from `view.stores`. Played on and Counts as keep the game's defaults (the frame has no row for them). Menu saves from anywhere in the dialog (not while a list is open), A on Save saves too, B cancels, and the save goes through `useUndoable`, so the Undo toast appears as it does on the desktop. Validation is `useLogForm`'s: the length must be at least `min_minutes` (the stepper's floor is 15). Y opens it from Tonight (the game under focus), the card (this game) and, with no page binding, from anywhere else (`padActions`: Y falls back to `openLog` when no page took it, no layer is open and first run is not showing).
- **Other pickers on a pad**: Place the missing hours steps minutes (15) and start time (30) per day with steppers, Menu places the hours; the Add a day select is a `ChoiceSelect`. Edit session uses a `DateTimeStepper` for each end and Split uses a stepper; both save on Menu. The card's "Log time" form (Fix hours, as a session) uses `DayRow` and a stepper, and Fix total hours shows its value as text between the existing minus and plus. The Library's Add to shelf keeps its step 4 `TvShelfPicker`.
- **Prompts**: `card` is A Play, X Up next, Y Log missed time, LT Previous section, RT Next section, RS Scroll, B Back; `log` is A Choose, D-pad Move, Menu Save, B Cancel (Place the hours and the session dialogs register the same list through `usePrompts` at `LAYER_RANK`); `choice` is A Choose, D-pad Move, B Close and `ListChoice` registers it above any dialog's list (`LAYER_RANK + 1`); Year gains Y Log missed time. `plannedFor` is empty from step 6.
- Deviations from the frames: the card's below-the-fold content is the existing tabs, not the frame's inline "Recent sessions" list; the status list is a centred dialog, not anchored over the button; the card has a Back button for the mouse where the frame has a B glyph chip; the Earlier list reaches eight weeks back, though the Log dialog's fixture and Rust list only fourteen days (an earlier day is accepted by `log_session` as any past date); Finish by chips are computed in `pad/dates.ts` (the week ends on Sunday), which is date logic outside `moth-core`: it should move there if another platform needs the same chips.

### Year, Settings and menus on the pad (step 6)

- **Year**: focus starts on Play your Rewind (`yr:rewind`, `data-pad-start`); right reaches the three covers. LT and RT switch the tabs through `usePadTabs` without moving focus and stop at the ends; the tab list is `data-pad-skip` in TV mode (the period chips are not: their radios cover the chip in TV mode, `tv-year.css`). Focus memory is per tab (`useFocusMemory("year:<tab>")`): it applies when focus was lost with the old tab's content, so focus sitting on Play your Rewind stays there. Down and the right stick scroll; the prompt bar names the neighbouring tabs (`promptsFor("year", { tab, prev, next, rewind })`). LB is left out of Year's bar because the top bar already draws LB and RB beside the tabs, and the bar did not fit a Deck with it.
- **Chart stepping** (`screens/year/chartFocus.ts`): `useChartStop()` returns, in TV mode only, the attributes that make one bar a stop (`tabIndex 0`, `role="img"`, an `aria-label` of "label, value", `data-focus-key="yr:<chart>:<index>"`, `data-chart`, and the value and label as data attributes). `ChartCard` (and `WeekGlance`, whose key figure sits outside a card) read the focused stop from `focus` events and hand it to `KeyFigure`'s `focused` prop, so the number and caption follow focus and return to the headline when focus leaves the chart; a readout line under the chart repeats it (it also stands in for the 13 px heat-map days). `stepChart` is the D-pad inside a chart (a `pad-left/right/up/down` handler registered once by `Year`): left and right step bars, up and down step a vertical list (devices, library rows), the heat map steps a week left and right and a day up and down, and at the end of a chart a press stays put along its axis and leaves it across it. Charts with stops: hours by month, hour of day, your week, day by day, how long you play, the Sessions week columns, coming in and going out, what you added, stores, devices, library by store, genre mix. Values come from the view models as they are: month bars `hours_label`, the others from the `tip` ("label · value"), so no Rust type changed.
- **Not stepped**: the running total (its points are fractions of a chart, with no per-point value in `RunningChart`; it keeps the headline), the treemap, spans and HowLongToBeat rows (every row is already a game button).
- **Settings** (`useSettingsPad.ts`): up and down move through the group list and each group shows as it takes focus; right enters its rows on the row that last had focus in that group (`rememberRow`); every control in the open group gets a focus key from its own label (`st:<group>:<label>`), so focus survives a refresh. Left at the left edge of a row and B go back to the list; B in the list leaves Settings (Tonight). `SegmentedControl list` renders a `ChoiceSelect` in TV mode, so every Settings choice opens a `ListChoice`. A store whose sign-in needs a browser shows "Connect stores on your computer" and an "I've connected" check (a refresh) instead of Connect; stores connected on this machine keep Sync. No QR code and no short link.
- **Text on a pad** (`pad/useTvKeyboard.tsx`, `KeyboardDialog.tsx`): A on an ordinary text field opens the on-screen keyboard in a dialog that edits the real field through its own `onChange`; a mouse click does not. Wired: every `Input` (profile name, Steam ID, the code box, the PlayStation and Switch paste box, store sign-in fields), the API and Steam key box, the password field, the Add game name and the type-DELETE box. Step 8 wired the rest: the first-run name and handle, the Library filters panel's new-shelf box, the Same game and Unmatched searches, How it starts' environment box and the problem report text (`PlainInput` / `PlainTextarea` in `components/Input.tsx`; on the desktop they render the plain element). Shelf renaming does not exist in the UI yet.
- **Needs you and the command list**: View opens the inbox with focus on its first action; the action buttons are 64 px and the D-pad moves between them; A presses one; View and B close it. The command list highlights the row A runs (up and down move it); Y opens the on-screen keyboard over its search box; the palette bindings answer only while the palette is the top layer, so a keyboard or list opened over it gets the buttons.
- **Grid dialogs**: A on a fill-hours row's hours box opens `StepDialog` (a `NumberStepper` in half-hour steps, Menu or Done closes it); the arrivals and finished-when buttons are 64 px and answer to A.
- **Stop and save undo** (`src-tauri/src/live.rs`): `live_stop` answers the live status plus `undo` (`LiveStopped`). The token undoes both halves: the saved session is deleted and the recording comes back, paused at the moment it stopped (the gap is not counted as play; Resume carries on). If something else is recording when Undo is pressed it refuses ("Something else is recording now...") and changes nothing. A stop that was too short to save restores the recording and deletes nothing. The tray's Stop has no toast and no token. The toast shows Undo on the desktop too, and View presses it on a pad. The `session_end` line already written to the event log stays.
- Prompts: `settings` is Group, Enter; `settings-rows` is Change, Move, Back; `inbox` and `palette` as before plus Y Search on the palette; `step` is Change, Move, Done, Close.
- Deviations from the frames: the heat map steps weeks left and right and days up and down (the grid's own geometry; weeks are columns), where the brief asked for days left and right; the inbox opens under the bell and shows every item in a scrolling panel (the frame shows five); a chart's readout line is an addition to the frame's "every bar carries its value".

### Coming back, disconnect, offline and Deck battery (step 7)

- **Coming back (frame 1s).** `moth-core/src/coming_back.rs` (`coming_back_view`, pure) builds the question from the session that just ended and the game's figures: the title ("1h 12m of Hades."), the sentence ("Saved from Steam, 21:02 to 22:14. That's 32.1h in, and about 27h left for you."), the footer ("Tonight 1h 12m · this week 19.1h"), the actions and which one holds focus. A session under 10 minutes asks nothing (`MIN_MINUTES`). The actions are Keep it in Up next (Add to Up next when the game is not queued), Mark finished (left out when the game is already finished) and "That wasn't Hades"; Keep is first and focused, except that within an hour of the estimate (`NEAR_FINISH_HOURS`, hours left from `estimate::pred_for`) Mark finished moves first and takes focus. `src-tauri/src/coming_back.rs` finds the latest tracked session of the game (ended within two hours) and the figures; the command is `get_coming_back(appid)` and answers null for a short or old session.
- **When it shows** (`screens/tonight/useComingBack.ts`, TV and Deck only; on the desktop the hook does nothing and a test pins that). It follows the live status: the game was recording, Moth lost the window focus at some point while it recorded (or never had it when the recording appeared: the game was started outside Moth), then the recording ended. The question is asked of the backend only when `document.hasFocus()` is true, immediately or on the next `focus` event. A recording that starts again hides it. Stop and save pressed inside Moth (the window never lost focus) asks nothing. Moth polls the live status every 4 s, so the layer appears within about 4 s of regaining focus.
- **The layer** (`screens/tonight/ComingBack.tsx`, layer `comingback`, above the game card and below dialogs): full screen, 64 px or taller buttons, cover left, no new dialog chrome. A chooses, X is Mark finished (the Finished now or before Moth dialog, then `setGameStatus` with an Undo toast), B or Escape is Not now. Every way out goes to Tonight (the frame: "B goes to Tonight and keeps the game where it was"). Add to Up next is `queueAdd` with its Undo toast. "That wasn't Hades" lists the other games from `getSwapView` in a `ListChoice` and moves the saved session with `editYearSession({ action: "move" })` (undoable). The recorded session stays recorded in every case but a move.
- **Controller disconnected (frame 1u)** (`pad/DisconnectOverlay.tsx`, layer `padlost`, the top layer): 3 seconds (`DISCONNECT_MS`) after the last pad goes away, if a pad was connected earlier, the last input was the pad, the window has the focus, the source really reads no pad and nothing is recording (`live` and `open_sessions` both empty). Any pad button dismisses it: `padActions` has a first rule for `padlost` that swallows every event and answers a press with Escape, so B and a stray A do the same and nothing reaches the page. It goes away by itself when the pad comes back, and returns only after a new disconnect. The copy is two constants in the component (no Rust view exists for it); the frame's sentence names the running game, which cannot apply because the overlay never shows during one.
- **Offline (frame 1v)**. The library is local, so nothing waits on the network: `get_library_view` and the shelves are local reads and the covers are `art://` files that load lazily. In TV mode `CoverArt` draws a missing cover (no address, or the file failed to load) as a flat surface tile with the game's name (`data-base="tile"`, `.m-cover-name`, sized with container units), and while a picture loads it shows the name under the image; the image fades in by opacity only (`.m-cover-img`, no transition under reduced motion) inside the box the page already sized, so nothing moves. CSS-background covers (plan bars, queue and goal thumbs) use `coverImage()`, which falls back to `flatArt()`, the flat tile colour, in TV mode; Tonight's hero, picks and Up next are `CoverArt` layers since 2026-11-25 (`setFlatCovers`, set by `DisplayProvider`). The offline note is the Tonight banner at 24 px with the frame's sentence ("Covers load then too"), also shown on Library and Year in TV mode. It has no dismiss button.
- **Deck battery**: see `docs/PERFORMANCE.md`, "Deck battery". `fx/battery.ts` sets `data-power="battery"`; the swarm canvases read it; the glow does not.
- Prompts: `comingback` is A Choose, D-pad Move, X Mark finished, B Not now (without X when the game is already finished); `padlost` is A Dismiss.
- Deviations from the frames: the frame's focused "Keep it in Up next" is amber and the other two are neutral, as built; the frame has three actions, so Set aside and Log extra time (named in the brief) are not on the layer, they stay one step away on the game card; the cover behind the text is the game's cover at 40 % in place of the hero image (Moth has no hero art); "Looking for a controller" in the disconnect card is a static dot.

### Step 8: polish, parity and the audit

- **Rewind and first run on the pad.** Rewind: A next (on Titles A brings the highlighted title to the lead and the prompt bar says so), B closes Rewind at once, X pause, LB and RB chapters, LT and RT five chapters, the end card focuses Watch again. First run: A presses the focused button, or opens the keyboard on a text field (`padActions` `firstrun-primary`), B and LB back, RB next where the screen allows it, X swaps a pick, Start is focused on First three. The first run registers its own prompts (`firstRunPrompts`) at `LAYER_RANK` while no dialog is over it, and the share panel is a plain dialog layer. The keyboard says Done on Menu when it edits a field in a dialog and Show results in the Library search.
- **Audit, with a mocked Gamepad** (standard mapping, Xbox 360 id) at 1920x1080 `?tv=1`, plus Deck values by hand (`data-deck`, `--ui-zoom` 1.125). For every screen the D-pad graph was walked (each control focused, each direction pressed, reachability from the start stop and a way back checked). Fixed: plain dialogs (Arrivals, Place hours, Finished, Report, share panel and the rest) were not layers, so the prompt bar showed the page's buttons and page handlers still answered behind them; A did nothing on a first-run text field; the Name fields, the new-shelf box, the Same game and Unmatched searches and the report and environment boxes had no keyboard; small targets (small and icon buttons the lamp style pinned at 28 to 36 px, the plan bars, switches, the top-bar brand, the palette search, the Games at once stepper) and the 18 to 22 px text on Tonight, Library, Year, the card, Settings, Rewind and first run (`styles/tv-floor.css`, with a test that every class it names still exists); the filters panel scrolled its last rows under the prompt bar. Left as drawn: chart micro labels and day cells, the Rewind progress segments, badges.
- **Moved to `moth-core`:** nothing. `pad/dates.ts` is twenty small synchronous functions that steppers call on every press (repeating every 70 ms) and that chips and week lists compute while rendering; a backend round trip per press would be slower and every consumer would become asynchronous. If another platform needs the same chips, port the file to `moth-core/src/pad_dates.rs` (all dates are arguments already, so it is a straight translation) and expose it through one view.

### On-device test script for Nenad

Run these in order on the device; each line says what you should see. T1 first: if it fails, nothing else will work.

- T1. Open DevTools, press a button on the pad, run `navigator.getGamepads()`; note `id` and `mapping`. Empty means the webview does not expose the pad and the Rust fallback is needed; `mapping` must be `"standard"`.
- T2. Tonight cold start: one A plays the top pick (recording only, step 3); down then right then A plays another pick; down again to Up next, X for the menu, hold X to carry a cover. The prompt bar never covers the focused item.
- T3. Library: hold X for select mode, Y for filters, RT jumps a shelf, search with the keyboard. B steps back one level each time and never quits Moth.
- T4. Menu with a game running, then alt-tab: the pad must do nothing in Moth while the game has focus.
- T5. Pad power off: after 3 s the "Controller disconnected" overlay on TV, never during a game.
- T6. Mouse moves hide the ring and prompts; the next pad press restores them on the same element. With Steam's Desktop Configuration the pad reads as keyboard and mouse: Enter and Escape work and no prompts show.
- T7. Deck unplug AC: the swarm stops, the glow stays.
- T8. Library, A on a cover: the card fills the screen in two columns (cover, status and name left; actions, tabs and the Overview right) with Play focused; X toggles Up next, Y opens the status list (B returns to the status chip), LB and RB (or LT and RT) change section, Down from Play reaches the tabs, the right stick scrolls, B returns to the same cover. Moths fly behind the cover; with reduced motion on, or a Deck on battery, they do not and the glow stays.
- T9. Card, Y or A on the status chip under the cover: the list opens on the current status; Finished asks "When did you finish?".
- T10. Y on Tonight or Year (on a card Y opens the status; use its Log missed time button): Log missed time with focus on plus; days and Earlier, plus and minus, Menu saves, the toast offers Undo with View.
- T11. Play a game from Moth (or start one in Steam) for 10 minutes or more, quit it: when Moth has the focus back, "Welcome back" fills the screen within about 4 s with the likeliest answer focused (Mark finished when the game is within an hour of its estimate, otherwise Keep it in Up next). A under 10 minutes shows nothing. X is Mark finished, B returns to Tonight. "That wasn't ..." lists other games and the Undo toast moves the session back. Pressing Stop and save inside Moth shows nothing.
- T12. With Moth in front and no game running, hold the pad's power button: after 3 s "Controller disconnected" appears; any button dismisses it; it does not come back until the next disconnect. With a game running (Moth in the background) nothing appears when the pad drops.
- T13. Unplug the network and cold start Moth in TV mode: Library rows and names appear at once, focus is in place, covers that were never cached are flat tiles with the name, and the offline note shows at 24 px. Plug the network in: art fades in without anything moving.
- T14. Deck: with Effects on Auto and the charger plugged in, the moth swarm flies on Tonight's live cover; unplug the charger: within a minute (or when you return to Moth) the swarm stops and the glow stays; plug in again and it returns. Effects set to Full ignores the battery.
- T15 (step 8). Year, then Play your Rewind with A: A walks the chapters, X pauses, LT and RT jump five, B on chapter 1 closes; on Titles the prompt says A brings a title to the lead, Down walks the list; the end card has Watch again focused.
- T16 (step 8). Settings, Profile: A on the display name opens the keyboard; a Display row opens a list, A picks and focus returns to the row; B goes group list, then Tonight.
- T17 (step 8). Start Moth with first run due (Settings, Replay setup): Name step A opens the keyboard on the name and the handle; every step shows A, Move, B, RB in the bar; on First three Start is focused and X swaps a pick; B goes back a step.
- T18 (step 8). Leave a dialog open (for example the "games arrived" question): the bar shows A Choose, Move, B Cancel, not the page's buttons, and X or Y do nothing behind it.

T11 to T14 are the step 7 checks; T15 to T18 are the step 8 checks.


### Phase E: View, hint rows and dialog focus (v22 request 11)

- **View is a hold button only while a screen asks for it.** `PadStateOptions.holdable` is asked once per press. `PadProvider` answers true for View only when a `pad-view-hold` handler is registered (the repair banner) and no layer is open; then a short press fires on release and a hold dismisses. On every other screen View fires on press, so the inbox toggle and Undo are immediate.
- **`usePadAction(..., { first: true })`** puts a handler ahead of newer ones: Undo on a toast and the toast's X action beat the banner, the page and Tonight.
- **The hint row can be patched** (`usePromptPatch`): the repair banner names View "Send a report", a toast names View "Undo" and X by its action label. Patches ride on top of whichever list is showing; toast patches also apply over a layer.
- **Per-screen hint rows** live in `pad/prompts.ts` (`pair-*`, `report`, `sent-report`, `sync-status`, `decisions`, `problems`). Menu is never overridden. Page-level rows register at rank 1 or 2 and only while focus is inside (decisions, problems).
- **Dialog focus on TV** goes to `[data-pad-start]`, else the primary action, else the first control in the body, never the close X. A dialog marks `data-stick-focus` inside its body for the right stick (Send a report, the keypad). Pairing focuses its first choice once the view loads, and the keypad opens on the last key used (0 the first time).
- The keypad's B (delete) listens on `window` in the capture phase, so it wins over the dialog's Escape trap however the two were mounted.
- The scripted audit is `pad/audit/audit.test.tsx` (harness in `auditHarness.tsx`): it drives the real pad table with a fake pad and asserts first focus, hint labels, B, and View/X on banner and toast.

## Review round: shell hardening (PR 17)

- **Keyboard TV navigation and dialogs.** `spatialNav.scopeOf` looks for the newest `[role=dialog]` in the whole document, not only inside the shell root, because dialogs, sheets, the palette and Coming back are portalled to `document.body`; arrow keys no longer move focus behind a modal. The gamepad path and the keyboard path now share that rule.
- **Lazy chunks.** A failed `lazyNamed` load drops its cached promise, so "Try again" and the next idle preload retry it.
- **Problem recording never loops.** `reportProblem` (`shell/problems.ts`) swallows both sync throws and rejections of `recordProblem`/`noteScreen`, and the `unhandledrejection` handler ignores promises it created itself. `api/tauri.ts` `subscribe` also catches a rejected `listen`.
- **Prompts.** Fill-hours refetches when the shell revision changes while arrivals blocked it (tracked in a ref, so the blocked flag flipping no longer causes a second identical fetch). An arrivals answer that fails keeps the question open so it can be retried.
- **Live and sync.** The live poll is one chain with an in-flight flag (a visibility change during a request queues one more poll right after it instead of starting a second chain); an unchanged idle status keeps the previous state so the shell does not re-render every 4 s (a ticking session always updates, its `fetchedAt` drives the clock). `SyncProvider.start` ignores a call while a sync runs and only the run that owns the flag clears it; a synchronous throw while starting also releases it and is reported, so later syncs still run.
- **Registries.** `useCommands` / `useInboxItems` register stable items whose `run` calls the latest closure through a ref, so the registry's signature-only change check can no longer leave stale handlers. The signature covers every displayed field (sub, icon, tone, keywords, each action's label, icon and primary flag), so changed text or icons reach the palette and inbox. A `leading` node is still taken from the render that last changed the visible signature (no host sets one today). `Shell`'s nav commands are memoised.
- **Header.** When the live pill squeezes search and the gear out of the header on a narrow desktop, the avatar menu lists its `mobile_only` entries (Search, Settings) so they stay reachable.
- **Layers.** `/` no longer opens the palette over an open layer. First run has its own Suspense boundary so another dialog loading never hides it.
- **Focus trap.** It leaves focus alone when a child already took it (`autoFocus`), instead of jumping to the first field or button; this is also what keeps the on-screen keyboard's remembered key focused.
- **One request at a time.** `useSingleFlight` guards save in Log, Add, Place hours and Unmatched (buttons disabled while pending; Place hours' "Use suggested days for all games" closes only when the save succeeded, so a failure keeps the form); Auth ignores a second submit in flight (the password box is cleared on the first).
- **Review loop round 2 (frontend).** `PartBoundary` takes `onFail` (releases the state that owns the part: `closeGame`, `closeDialog`, `closeRewind`, the palette's `hide`, first run off) and `resetKey` (the part draws again when its owning state changes, as `ScreenBoundary` does on `screen`). `Ctrl+K` waits only for a modal layer (`KeyCtx.modalOpen`; `NON_MODAL_LAYERS` are the inbox, avatar menu, palette and game card). First run catches every failed read and shows a Retry / Skip setup state: the message is the backend error's own text, and the two button labels "Retry" and "Skip setup" are the one fixed-English exception (there is no backend copy before the first read succeeds). `useSingleFlight` also guards the pad Log dialog, the card's missed-session form (which now resets after saving) and Edit, Split and Move; "A missed session" is offered only when the card's game is in `LogSessionView.games`. `Timeline` is keyed by the week so picked sessions never carry over to another week. `setStatus` resolves `true` only when applied, so the fill-hours question is not asked after a failure. `shell/cover.ts` and `data-covered` were deleted in round 15.
- **Not changed.** `DisplayProvider` still sets the flat-cover flag during render: covers read it in their own render, so an effect would paint the first TV frame with the wrong placeholder. Play wording (`usePlayGame`), `supportPill` and `bellLabel` wording still live in TS; move them to Rust later.

## Brand map: store and device colours and logos (Phase 17)

One map, `src/brand/brands.ts`, decides the colour, label and logo of every device and store (ALIGNMENT §1.3). Nothing else
hard-codes a platform colour in the UI. Green belongs to Xbox alone (a test enforces it). Exports others import:

- `brandOf(raw)`, `brandColor(raw)`, `brandLabel(raw)`, `brandInitial(raw)`, `brandIdOf(raw)`, `brandInk(raw)`, `orderStores(names)`,
  `storeBarLabel(names)`, `BEFORE_MOTH_BACKGROUND`, `BRANDS`, `BRAND_IDS`, `logoUrl(name)`.
- `components/BrandLogo.tsx`: `<BrandLogo id size tile tint color label />`; `components/StoreBar.tsx`: `<StoreBar stores />`.

`raw` is anything the app emits: a Rust logo key (`steam_deck`, `google_play`), a display name (`Steam`, `Nintendo`, `itch.io`,
`Xbox Series X`) or a device (`PS5`, `PS4`, `PS3` all resolve to PlayStation). Anything unknown (Heroic, Lutris, HoYoverse, "Unknown device")
becomes a neutral tile with its initial, which is the fallback rule from the handoff. Before Moth has no logo: it is the hatched swatch.

Logos are bundled local SVGs in `src/brand/logos/`, drawn as a CSS mask tinted with the brand colour (never a CDN, so the app
works offline). Sources (2026-10-18): the official Simple Icons files (CC0) for Steam, Steam Deck, GOG, Epic, PlayStation, Android and
Google Play (simple-icons 16.35.0), and Xbox, Nintendo Switch and Windows from simple-icons 11.14.0, which still carried the marks later
releases dropped. Hand and generic are Phosphor glyphs. To refresh one, drop a single-colour SVG over the same name; masks use alpha.

To add a store: add its id to `BrandId` and `BRANDS` (colour, label, `logo: null` for the initial-letter tile), add its spellings to
`ALIASES`, drop `<name>.svg` into `logos/` and list the name in `LogoName`; `brands.test.ts` fails if a mapped logo file is missing.
Place it in `STORE_ORDER` only if the Library tile should list it ahead of "the rest". The Rust side still emits its own `color` on the
Year and Rewind views; the Platforms tab and Rewind use the map's colour for any name the map knows and keep Rust's for the rest.

## Phase 17 steps 1, 4 and 7: tokens, Year Overview, Year card (2026-10-18)

- **One selected state.** `tokens.css` holds `--sel-bg` (.10), `--sel-ring` (.30 inset), `--sel-text` and `--sel-weight`; the segmented control, top nav, sheet tabs, chips, settings nav and the TV equivalents all read them, so a selection is never amber (amber is live, the primary action and Log). `styles/tokens.test.ts` parses every stylesheet and fails on a selected-state rule that uses amber; the Library check marks and the Rewind "now" segment are listed there as not being selections. TV keeps its cream focus ring on top of the same fill.
- **Lamp buttons.** `.btn` is 12px (TV: `calc(18 * var(--tv-u))`), the primary is the lamp gradient with an inset highlight, the secondary a neutral 1px ring. `moth-lamp.css` and `moth-identity-v18.css` now agree; the identity file no longer overrides them. Radii follow the scale in `tokens.css` (`--radius-*`).
- **Overview.** `Glance.tsx` draws At a glance (four cards, each opening its tab through `onTab`) and Shelf balance; both come ready-made from `moth-core` and follow the period switch. The device card uses `BrandLogo` and `brandColor`. Next milestones is gone.
- **Month by month.** `MonthPicker.tsx` is the top row of `ChapterPanel` (a `tablist`, arrow keys move focus); a tile click re-queries the chapter, so the panel below switches in place. The strip always shows January to December (`MonthCell.empty` = no play: dim, not openable). Only a month that is over and has play is `lit` and shows its top game's cover, whole, as a small portrait; the running month stays unlit until it ends. The all-time window lists one cell per calendar year (`month` 0, `kind` year; a year without play is an empty cell) and the month window lists the weeks of the shown month (`kind` week); see src-tauri/README.md "Overview strip".
- **Year card header** is avatar, name and handle; the player-type chip and `card.kind` are gone.

## Phase 17 step 5: game card, desktop (2026-10-18)

- **Layout.** `CardHeader` (cover, status chip, name, meta, copies with store logos) → `CardActionBar` (Play, Up next with its position, `+` or the bell, `···`) → `CardAlerts` (lavender strip: store-hours mismatch, subscription leaving, or "hidden") → tabs Overview · Sessions · Achievements · Details (v24 frame 32; `AchievementsPane` draws progress, rarity bands and three highlights).
- **`PopMenu`** is the one menu: on a desktop it drops under its button (focus trap, arrows, Escape closes the menu before the card); in TV mode the same items open the pad's `ListChoice`, so the status list, `···` and the ownership menus all work with a controller. `StatusControl` owns the chip, the menu (order Playing, Finished, Set aside, Endless, Dropped; Never played only while it applies), the "When did you finish?" dialog and the fill-hours ask; "Finished before Moth" is the menu's foot on a desktop and a row of the action bar on TV.
- **Hide from library** (`HideFromLibraryDialog`) asks why because the two reasons count differently (`hideGame`). A hidden or not-a-game card shows the lavender strip with Show again (`showGameAgain`) and the `···` menu swaps Hide for Show again. The old Set aside button, Remove from library, Not a game and Same game as… are gone; `SameGameDialog` now backs "Add another copy" (`getAddCopyCandidates`/`addCopy`).
- **Overview.** Stats are positional (played pink, left amber, third lavender; a late tone is coral); the third stat is whatever the backend sends (Last played / Done around), not a session count. The bar's fill is the sum of `segments`, the cream mark is you, the teal mark is the `main` mark ("Credits for you"); other marks are neutral ticks. The plan is the only box. Where your hours come from draws `where_hours.bar` only (device colours and logos from `brand/`, Before Moth hatched). Achievements show when `overview.achievements` is not null; names and dates are empty until the sync keeps them, so rows fall back to a generic line and the rarest is marked.
- **Sessions** use `days`; `recent` and `earlier_label` are unused. "Total looks wrong?" reveals the existing `FixHoursBox`.
- **Details** is four `.cd-sec` sections. Ownership is per copy (`setCopyOwnership`). Split is a button with two copies and a menu with more. "Look it up" has no backend of its own: it runs `syncLibrary` and refetches (assumption, see report).
- **`···` on Details → On this computer** is the same `MoreMenu` without the folder and store entries it already has as buttons. Remote Play buttons live only in `···` now.
- **Removed from `MothApi`:** `setHidden`, `setOwnership`, `setGameKind`, `sameGame`, `getSameGameCandidates`, `notSameGame` (the Rust commands are still registered).

**Your Rewinds (Phase 18 step 3).** `RewindsDialog` lists the saved month and year Rewinds (`listSavedRewinds`, newest first) with a play button (its label comes from Rust) and Rebuild (`rebuildRewind`, undoable). It opens from the account menu's `rewinds` item and from the Your Rewinds button beside the Year card's Rewind button, both through `useOverlays().openRewinds`.

## Phone layout (Phase 19 step 2)

A phone is `layout.mobile` (width under 720) and not TV. `Shell` sets `data-phone`, `data-strip` (the Log strip shows) and `data-sheet` (a game card is open: tabs and strip hide), plus `--ts`, the text scale. `useTextScale` measures a hidden 100px probe, because Android's system text size reaches the page as text zoom; it is clamped to 1-2 (200%).

- **Log strip** (`LogStrip.tsx`): docked above the tabs; hidden under a dialog, the palette, a game sheet and Rewind. Tapping opens Quick log. The Timer button comes with step 3.
- **You** (`screens/you/You.tsx`): opened from the avatar, with Back to the screen you came from. It shows the local profile, "Needs you" and the account-menu entries except Search, Year, Settings, Sign in and Support (the phone has no accounts and shows no supporter link). A Devices list arrives with sync.
- **Search** is a 44px header button on Tonight only; the inbox bell is desktop-only; there is no header support pill (the Support entry is in the account menu and Settings, hidden while `SUPPORT_URL` is empty).
- Tests: `phone.test.tsx` sets `window.innerWidth` to 390 before rendering. Compared by eye against `design_handoff_moth_v21/screenshots/alignment/phone-1c` and `phone-7b` at 390px.

## Sharing the Rewind card on a phone

On a phone the share step leads with **Share**, which renders the 1080x1920 card and calls `api.shareShareImage`.
The Tauri adapter uses the webview's Web Share API with the PNG as a file; where it is missing (`canShare` false)
it returns `"unsupported"` and the page falls back to Save image. Pending a real device: whether Android's
WebView offers file sharing. If it does not, a Kotlin plugin opening `Intent.ACTION_SEND` with the PNG replaces the
adapter body, and nothing else changes.

## Device pass (Phase 19 step 5)

Run the phone in the emulator, then work through the pending list on a real phone.

**Emulator** (inside `nix develop .#android`, from the repo root):

1. `sdkmanager --list_installed` should show platform 35 or 36. Create a device once:
   `avdmanager create avd -n moth -k "system-images;android-35;google_apis;x86_64" -d pixel_7`
   (add the system image to the flake's `composeAndroidPackages` if it is missing).
2. `emulator -avd moth -no-snapshot` in one terminal; wait for `adb devices` to list it.
3. `cargo tauri android dev` builds, installs and starts Moth with the Vite dev server.
4. For the layout, compare against `design_handoff_moth_v21/screenshots/alignment/phone-*.jpg`:
   three tabs, 52px Log strip with Log play and Timer, the avatar opening You, the 44px search on Tonight,
   the full-height game-card sheet. Set Settings > Font size to the largest size and to 200% with
   `adb shell settings put system font_scale 2.0`; nothing may clip or scroll sideways.
5. In the browser the same layout is `npm --prefix app run dev` at 390px wide (Playwright).

**To check on a real device** (an emulator cannot show these; the code for each is written and compiles for `aarch64-linux-android`):

| Item | What to do and what should happen |
|---|---|
| Usage access | Settings > Phone games > Open usage settings, grant Moth, return: the row reads "granted" and the suggestions list fills from the last 7 days. |
| Phone games | Map an installed app to a library game; play it for a minute, return to Moth: a measured "Phone" session appears (import runs on open, on return and every 15 minutes). |
| Keystore | Connect Google Drive or set a sync key; `files/…/*.sealed` exist and no plain `sync_key` / `*_auth.json` remains. |
| Share sheet | Rewind > Share: the system chooser opens with the PNG. If the plugin rejects the path the card falls back to Save. |
| Launch from a card | Play on a mapped game opens that app; an unmapped game starts the timer instead. |
| Timer notification | Start a timer: an ongoing "Playing" notification updates every minute; after 3 h it asks "Still playing?" (allow notifications when asked). |
| Store sign-in | GOG and Epic show the paste-code steps; "Open the sign-in page" opens the system browser, paste the code or the address you land on. |
| Large text at 200% on a real display | The probe in the browser reads scale 1; only unit-tested. |

## Review loop frontend round 3

- A dialog that loads its own data (`LogDialog`, `PlaceHoursDialog`'s group, `ExperimentalConnectDialog`) toasts and calls `onClose` when the load fails, so no invisible dialog stays registered. The latest `onClose` is kept in a ref (updated in an effect) so an inline callback does not restart the load.
- `PartBoundary` for the header resets on `shell.screen`, so a crashed header retries on navigation.
- Finish by (desktop date input) commits on blur or Enter, like the total-hours box; the missed-session log view loads only when that mode is picked; Timeline merge and delete are single-flight; the first-run hours stepper clamps to 2..40 locally (Rust's `HOURS_RANGE` stays the authority). Tests: `src/reviewLoop3.test.tsx`.

## Review loop frontend round 4

- `ShellApi.navToken` changes on every `go`. A screen that is already open (Settings, Year) compares it with the token it saw and reads `requestedTab` / `takeSection` then, so Reconnect, Open sync settings, Choose folder and inbox Open switch tab or section without a remount. `takeSection` is consumed on every request, so a section never leaks into a later visit.
- `DeviceSync` reloads its `SyncView` on every revision, and closing `PairFlow` bumps the revision, so a LAN edit never sends a stale peer list.
- Single-flight guards (`useSingleFlight`, or a ref in `useLibraryData.mutate`) cover library mutations, card changes and the bell, Same game, Change cover and the Needs-you suggested days. A second call while one is pending is ignored.
- Pad tests wait for focus to land inside the dialog (an effect-driven signal) before pressing a button; `findByRole` alone is not enough under load.
- `PlaceHoursDialog` closes on a failed reload only while no view has loaded; later failures toast and keep the edited rows. A failed Place or Not played shows its reason inside the dialog; when the reload after it closes the dialog or moves to the next game, the form toasts the reason as it unmounts (not after Cancel or a success). `UnmatchedDialog` toasts a refused answer, reloads, and closes when the program is no longer waiting. `ProblemsList` forgets a fixed problem's hide state when it leaves or recurs. `FinishByDate` flushes its draft on unmount.
- The old `reviewLoop3.test.tsx` tests now sit next to their components.

## Review loop frontend round 5

- `usePadAction` depends on `shell.padBinds` and `shell.keyCtx` (both stable), not the whole shell value. The shell value is rebuilt on every change, and depending on it re-registered every handler, which made the parent screen the newest handler and stole X/Y/Menu/B from the on-screen keyboard's dialog or panel. `ShellProvider` also memoizes `layers`, `tvTabs`, `palette`, `inbox`, `profile`, `rewind` and `firstRun`, so `useLayer` and the pad provider no longer re-subscribe on each change. Tests: the Filters shelf-name keyboard (`TvLibrary.test.tsx`) and the report-note keyboard (`SendReportPad.test.tsx`).
- Settings closes Sync status when `go` asks for a tab or section.
- `DeviceSync` and `SyncStatus` share the newest-wins rule (issued/applied counters): a reload that started before a change cannot overwrite it, and a dropped load no longer clears a newer error. Sync now in `SyncStatus` and `useTonightData.mutate` are single-flight like Library's.
- `brand/art.ts` caches hold at most 400 entries (least recently used goes first).
- ~~Open: `LiveProvider` re-renders the whole app every 4 s~~ Fixed 2026-12-09, see "Shell performance".

## Review loop frontend round 6

- Newest-wins stamps the result when the job completes, not when it starts (`DeviceSync.apply`, `SyncStatus.apply` and `rename`): a reload that landed while a folder pick was pending is older than the pick's fresh view. A failed poll sets the error only when no newer view has been applied.
- `FirstThree` remembers the appid a person swapped to per slot (not an index into the alternates), falls back to the first free option when it is gone, and never hands one appid to two slots. `useFirstRun.reload` is newest-wins and toasts a failed reload once until a reload succeeds; progress refetch is a throttle (one reload per 400 ms while progress keeps arriving), not a debounce that never fires.
- Error nets: `RootBoundary` (main.tsx) shows Try again / Reload for a crash above the providers. `PartBoundary` also wraps the TV top bar, banners, log strip, bottom tabs, Coming back host, prompt bar, the arrivals and hours prompts, and the permission, public page and Rewinds dialogs (the permission dialog's `onFail` answers "later" so `ensureNotifications` never waits forever).
- `ensureNotifications` resolves a still-pending earlier ask before opening a new one. `PhoneGames` reads again on `visibilitychange`, so Grant disappears after the person comes back from Android settings.
- `brand/art.ts` caches hold at most 3000 entries. The `data-motion` rule for `.ss-dot` is gone (`fx.css` covers it).

## Review loop round 15 (frontend)

- **Toast above the Log strip.** `LogStrip` publishes `--toast-lift` on `<html>` while mounted (`stripClearance(ts)`: tabs plus strip at the shell's text scale, 22 px of gap and the bottom safe-area inset); on screens under 720 px `.m-toast` and `.m-bulk` sit at `bottom: var(--toast-lift, 84px)`.
- **Fonts.** `styles/fonts.ts` imports the whole-weight fontsource files (`500.css`, ...), which declare every subset with `unicode-range`, so Latin Extended and Cyrillic come from the bundled files and the browser loads only the subsets a page uses. Geist Mono 400, 500 and 600 are bundled.
- **Update row.** The round-14 "restart pending" state was removed: the frontend cannot tell Deb or Apk installs (which only open an installer) from a real install. It returns once `InstallOutcome` carries `restart_pending`.
- **Sync code.** "Copy code" clears the clipboard after 30 s (`clipboardClear.ts`): if the clipboard still holds the code, or cannot be read, it is overwritten with an empty string.
- **Text colour.** `--c-neutral-600` text uses `#8a84a3` (5.2:1 on `#15131f`, 5.5:1 on `#0b0a12`); the old `#6d6786` stays for strokes, dots and icons (3.4:1, enough for graphics).

## v24 panel grid (visual update, step 1)

Year charts are panels in a twelve-column `PanelGrid` (`components/PanelGrid.tsx`, hook and context in `panelContext.ts`, styles in `styles/panels.css`). `ChartCard` is the unified panel: a grip, the title (click it to open the panel to full width, click again to close), the existing collapse toggle, then the key figure and note. Sizes are `s` (4 columns), `m` (6) and `l` (12); narrow containers fold `s` to 6 and `m` to 12. Panels reorder by dragging the grip or with the arrow keys on it; the order is kept per tab in `localStorage["moth-v24-panels"]` and moves with a 240 ms FLIP animation (skipped under reduced motion). The collapse toggle stays although v24 omits it. Overview and Tonight panels, the Library panels and the store logos in the filters follow in later steps.

Step 2 (Library): the "At a glance" band and the Games toolbar, filters and tiles are panels with the same header, and the filter checkboxes take v24's 16 px box, 4 px radius and `#3a3650` ring. The Store section is one column. Every Library function and option stays (Installed first, the installed badge, shelves, features and the rest); only the look changed.

### v24 panels, step 3 (Year sections, Settings)

Year Overview, Backlog, Records and At a glance sections are `pn` panels with the v24 15px/600 header. Settings sections are panel cards (16px radius, 1px `#221f31` ring, 17px header over a divider); the group sidebar stays because it is a working feature v24 omits. `PanelGrid`'s arrow-key handler captures the handle before the animation frame so it never reads a released event target.

### v24 panels, step 4 (Tonight, packing, tab order, phone filter sheet)

- Tonight's Up next, Plan, Week and Radar sit in a `PanelGrid tab="tonight"` with Picks and Last 7 nights. Up next and Plan are `l`, Week and Radar `m`; each has the grip and the click-to-open title. Order is saved per tab in `moth-v24-panels`.
- Panels are dynamic: `PanelGrid` measures its own width (`ResizeObserver`) and picks a tier (under 560px one column, under 960px two, otherwise three for `s`, two for `m`, one for `l`). `pack` then fills every row to 12 columns by sharing the row's leftover columns evenly (`--fill`; from 1800px wide `s`=3, `m`=4, `l`=6 columns), so a row never ends with a hole. An open panel is always 12 wide. Tonight's header actions wrap under the title when a panel is narrow.
- Year tabs now run Overview, Time, Games, Collection, Platforms, Taste, Sessions. Sessions stays (v24 omits it, the library functions are kept).
- On a phone the Library filters open as a bottom sheet: scrim, handle, chip-style options with an amber check, and a primary "Show N games" button. The lamp theme's mobile `aside` rule is overridden inside the sheet. The amber-check chips are the one allowed exception in `tokens.test.ts` to "selected states are never amber", because v24 specifies them.
- Not done: the two-column list inside an expanded panel from 760px.

- TV and Deck Library filters (frame 1g2): Store opens as two columns of 60px rows with a 26px logo; Local shows the `ph-hard-drives` icon in every filter surface. The focus ring (4px gap, 3px ring, scale 1.03) and the A/X/B prompts were already in place.

### v24 Tonight, step 5 (Tonight matches v24)

- Desktop order with no saved order: the compact Now card (180px cover, 40px title, 64px clock), then This week and Release radar side by side, Up next, Last 7 nights. Picks are a `tn_picks` panel: first in the grid while nothing is live (v24 puts its picks where the hero was), last while recording or paused (v24 hides them then; Moth keeps "Something else tonight?"). A saved order in `moth-v24-panels` still wins; ids it does not list go last, so old saves stay valid.
- Every Tonight panel uses `PanelHead` (grip and title) and `PanelBar` (the 13px `#b4aecb` line with the panel's actions on the right over a divider), from `components/PanelParts.tsx`. `PanelList` is v24's 40px row list (24px cover, name, 64px bar, mono value).
- This week draws Mon–Sun bars from `WeekView.tiles`. The tile carries its hours only as `fh` text, so `screens/tonight/hours.ts` reads "2.1h"/"36m" back for the bar height, the same way v24's `tpBars` does. Planned nights are a dashed 45% bar with "plan"; a bar opens its day's game, the bell keeps reminders and the goal stepper sits in the panel bar. "Top games this week" is the Year view's `sessions.week.palette` at week 0; Tonight now owns the one `useYearData` and hands it to Last 7 nights, and when that panel pages back the list reads the cached week-0 view.
- Up next is one timeline (`QueueTimeline.tsx`): numbered rows, drag handle, cover, name, a line from the plan ("Playing now", "Ready tonight", "After X · date"), the plan bar with "~Xh left" (`UpNextItem.meta`) on the `PlanView` axis, deadline flags, the Done date (`BarView.end_label`) and a More button that opens the card. Rows share one CSS subgrid so the tick header lines up. Hover shows move, play and remove; without hover, Reorder shows the move buttons. Plan opens "Games at once" and the plan note; the late line and the reality check stay visible. More than five rows fold behind "Show N more" unless the panel is open. Under 860px of panel width the track and ticks fold away.
- TV and Deck keep the Up next cover strip and the separate Your plan panel: move mode carries a cover with left and right, and the pad's focus stops and menu are built on the strip.
- Last 7 nights: range and week arrows on the left of the panel bar, Add missed time on the right, a 4px bar per day from `SessionsWeek.columns[].fraction` (amber today), and the device as a tinted brand tile.
- Not in Moth's data, so not drawn: v24's "Worth noting" panel, "More on your wishlist" under the radar, per-row "Move it up" for a late game, and the live game moved to the top of Up next (the queue keeps its own order so drag indices stay true).

### v24 polish for what v24 does not draw (step 6)

- Secondary text: every `#a09ab8`/`#a59fbc` text colour in `settings.css`, `components.css` and `overlay-dialogs.css` is now `--c-text-3` (`#b4aecb`), v24's floor for text on `#0b0a12`. The Rewind stylesheets keep their own palette.
- Settings: a field and its buttons share one grid row (`.st-name` and `.st-keyfield-row`, only when they hold a field, so button-only rows such as Test this device stay a plain row), so Save sits beside the input instead of under the hint. The Phone games "Pick a game" select takes the shared `input` look. The Settings header's ghost Sync all drops the top bar's ring. Rows that grow (the Steam key, game folders, emulated games) align to the top. The art line and the SteamGridDB key moved out from under the Stores card into their own Covers card. Disconnect is a plain ghost button like v24's (Delete all data stays the one red action). Between 720 and 959px the group list folds above the cards so the cards keep their width; phones keep their scrolling chip row.
- Page header actions (Library's Add game, Settings' Sync all) are ghost buttons, as v24 draws Add game, matching the panel bar actions.
- Picks: Play is a secondary button, the same control as the rest of the app, with the pad focus key and `Play <game>` label kept.
- Game card: the estimate sentence reads like Tonight's (14px, `#b4aecb`, mono figures in `#eeeaf7`), and "In your plan" is a divided section like "Where your hours come from" instead of a box inside the sheet. Card section dividers use `--c-divider`.
- The bulk bar and toasts are raised `#1a1826` bars with the `#2a2640` ring and a 14px radius; the bulk bar's clear button is the standard small icon button.

## Panel sizes (design-polish)

Opening a panel that ends up partly off screen scrolls it into view (`block: nearest`), smooth normally and instant under `prefers-reduced-motion`; closing never scrolls.

- Panels size themselves, and on the desktop layout they can be resized by hand (phone, TV and Steam Deck, also a Deck in the desktop screen mode, never resize and ignore saved sizes; `PanelGrid` reads `usePhone()` and `useDisplay().tv`/`.deck`, after the 2026-12-01 removal on every platform was walked back for desktop on 2026-12-03): dragging a closed panel's inline-end edge (the right edge, the left one in a right-to-left language; a 14px zone with a pill on hover) snaps its width to 3-12 columns, dragging its bottom edge sets the row's height and a `data-density` (glance, compact, roomy) its contents follow, Shift+Left/Right and Shift+Up/Down on the grip do the same (in right-to-left Shift+Left widens), and "Reset layout" clears order and sizes. The edge, the room to grow and the snap guide (`.pn-snap`, placed from the right in right-to-left) read the grid's computed `direction`. The grip's label and tooltip mention resizing only where it works (`Grid.sizable`, passed on as `PanelFrame.sizable`); elsewhere they say "Move {}: drag or use arrow keys." and "Drag to move." The resize pills follow the same rule: `PanelGrid` sets `data-sizable` on `.pg` only on the desktop layout and `panels.css` draws the inline-end and bottom pills only under it, so a phone, a TV or a Deck shows none. The bottom pill is centred from the inline start (`inset-inline-start: 50%`), so it stays centred in right-to-left. Plain Left and Right on the grip move a panel the way they point: in right-to-left Left moves it later in the order, Right earlier (Up and Down are unchanged); the TV arrange mode (`usePanelArrange`) mirrors the D-pad the same way. Under 560px only touch can resize (the bottom edge), so the bottom pill shows there, wider, only when the device has a touch pointer (`any-pointer: coarse`). Hand-set widths are ignored in a grid under 560px. `PanelGrid` keeps `moth-v24-panels` as `{ord: {tab: ids}, cols: {tab: {id: n}}, rows: {tab: {id: px}}}` (older saved `size` entries are ignored); panels with a hand-set width are packed first and the leftover columns go to the others. Each panel's `data-size` (s/m/l) picks its columns from the container tier: under 560px all 12, under 960px s=6 m=12 l=12, from 960px s=4 m=6 l=12, from 1800px s=3 m=4 l=6. Rows are packed in order and the columns left over in a row are shared evenly between its panels, so no row has a hole. A collapsed Year chart aligns to the top of its row instead of stretching.
- Motion: reorder and open/close settle in 240ms `cubic-bezier(.2,.7,.2,1)`. A panel that only moved slides (transform); a panel that changed size fades from 60% in place (never translated, because a translated resized panel slides across its neighbours). The panel being dragged is skipped by the FLIP (`data-dragging`).
- Ultrawide: the page cap (`mainMax` in `shell/layout.ts`, set inline on `.m-shell`) is 1480px below 1800px and 92% of the viewport from 1800px up (it used to stop at 2800px), so 3440x1440 is not boxed in; the gap stays 16px.

## Unchanged refetches (2026-11-03)

`useLibraryData`, `useTonightData`, `useYearData` and `useNightsData` compare a fetched view with the one they hold
(`sameView` in `shell/viewCache.ts`, JSON equality) and keep their state when nothing changed, so a revision bump or an
installed-changed refetch does not re-render the whole screen. No backend hash field: the comparison is cheaper than the
render it saves.

## Responsiveness (2026-11-23)

- **Benchmark build.** `VITE_BENCH=1 npx vite build --outDir dist-bench` makes a production build that still uses the in-memory fixture, the sibling `moth-themes` packs and the dev URL parameters (`?theme=`, `?games=`, `?scene=`). Serve it with `npx vite preview --outDir dist-bench --port 1433`. Measure with this build: the dev build runs React in development mode and overstates script time. `dist-bench/` is git-ignored, and an ordinary build drops all of this code, because `VITE_BENCH` is a build-time constant.
- **Large libraries.** `?games=1000` pads the Library with copies of its tiles. Copies are never live, so a padded library has the same one or two live covers as a real one; live copies had put 31 cover effects on the page.
- **No `:has()` on the root or on an open-ended subject.** `:root:has(.m-shell[data-phone])` (34 phone rules) made every DOM insertion or removal restyle the whole page, about 40,000 elements, so closing a game card over a 1,000-game Library took 824 ms. `Shell` now mirrors `data-phone` and `data-strip` onto `<html>`, and the rules read `:root[data-phone]` and `:root[data-strip]`. The panel grip rule `:has(> .pn-grip)`, which had no subject, now names its three heads. A `:has()` must name a specific element in front of it.
- **Input first.** `fx/loop.ts` notes the last wheel, scroll, key, tap or touch move. For `INPUT_QUIET_MS` (500 ms) after one, every effect loop draws at 30 fps, so the input gets the rest of the frame.
- **Frame meter.** `shell/FrameMeter.tsx` shows fps, slow frames (over 25 ms) and the 95th-percentile frame time in the corner, refreshed each second. It works in every build. Turn it on with `?fps`, Ctrl+Alt+F or a three-finger tap; the choice is remembered on that device (`localStorage`, key `moth.frameMeter`). It never records or sends anything. It is for checking real hardware: the Steam Deck, phones, ultrawide screens.
- **Still open.** Library covers are Steam's 600x900 images shown at about 150 px, and hiding them is the largest single scroll win in headless tests. A small thumbnail kept beside each cached cover (the `image` crate is already a dependency) is the next step if real hardware confirms it. Every Library cover also carries the dimming `filter`, and Void and Sweetheart filter every store bar; headless tests could not separate their cost from noise.

## Performance (pass nine)

Numbers in `../docs/PERFORMANCE.md` ("Pass nine: frontend"). Parts opened only on a click load from their own chunks like the
dialogs (`lazyNamed` inside `Deferred`): the goal editor and picker (Tonight's goal panel, Radar), the session dialog
(`Timeline`), the decision sheet's body and the on-screen keyboard. They open through `openWhenLoaded(parts, open)`, which sets the
opening state only once the chunks are in (at once when they already are), because a part that suspends on first render waits
at least 300 ms for React to reveal it even when its chunk took 20. `vite.config.ts`'s `core` group matches by path, so a
lazily used file under `components/`, `shell/` or `api/` lands in the startup chunk anyway; the group lists the ones that
should not (`CommandPalette`, `useWindowed`, `useProgressive`, `api/unavailable`). A new lazily used file there needs adding.

## Idle and lazy decisions (Nenad, 2026-11-24)

- **Screens wait for their chunk, then switch.** `go(screen)` (`ShellProvider`) runs through `openWhenLoaded` with the screen's
  chunks (`screenParts.ts`: Library, Year, Settings; none for Tonight and You). Until the chunk is in, the current screen, the tab
  marker (`aria-current`) and `shell.screen` stay as they were; then the switch runs exactly as before (scroll saved and restored,
  palette, inbox and profile closed, `navToken` bumped, the requested tab). Once preloaded, `go` switches in the same event. Each
  `go` takes a ticket and a waiting switch only runs if no later `go` came in, so Library-then-Plan while Library loads ends on
  Plan. Keyboard paging (`page`) counts from the screen last asked for, not the one still shown, so two quick presses move two
  pages as they did when the first switch was instant. A link to a Settings section sets the wanted section (`wantSection`)
  before its `go("settings")`, and Settings takes it when it mounts. A `go` to any other screen clears it, and so does the shell
  going away while a Settings switch still waits (frontend round 133): a Settings switch overridden while its chunk loaded used to
  leave the section set, so the screen switched to instead skipped its scroll restore and the next Settings visit opened on that
  old section rather than the remembered group. The `Deferred` placeholder stays for a cold start on a lazy screen (a
  `#library` hash) and for a chunk that fails (the switch still happens, so `ScreenBoundary` shows the error). Moving the three
  lazies into `screenParts.ts` (so `ShellProvider` can reach them) keeps their place in the idle preload: after the dialogs,
  now just before the palette instead of just after. Measured (production build with the DEV fixture, `vite preview`, headless Chrome at 1280x800, before and after
  alternated): a click on Library as soon as Tonight's queue is up, 1x, n=8: 363 ms and 9 busy frames before, 116 ms and none
  after (Tonight stays up for about 3 frames, then the Library); 4x, n=5: 520 ms with 4 busy frames before, 525 ms with none
  after; three seconds later (preloaded), n=6: 32 ms and 1 frame both.
- **The update inbox and the repair banner rest while Moth is hidden.** `useUpdateInbox` (every 10 minutes) and
  `RepairBanner` (every minute) poll through `useShownPoll`: a tick while `document.hidden` is skipped, and the first
  time the page is shown again after a skipped tick it looks once at once, so a banner that came up while Moth was in the
  background shows on return instead of up to a minute later. A hide and show with no tick in between asks nothing, so
  switching windows does not turn into calls. The other inboxes (`useDeviceInbox`, `useWatcherInbox`, ...) only skip and
  wait for their next tick, which is at most a minute.

## Theme key: files and drops (2026-11-25)

- **Three ways in, one path.** Settings › Display's Theme key row (`ThemeKey.tsx`) adds a key from the box (`importLicence`),
  from Load from file (`loadLicenceFile`: Rust opens the Open dialog and reads the file, at most 64 KB) or from a file dropped on
  the field (`importDroppedLicence`). Rust finds the key in the text the same way for all three, so the page never parses a key
  and never reads a file. Each answers with the sentence to show; the file and drop ways answer `null` when nothing was chosen
  or dropped, and then nothing is said. Only a pasted key clears the box; a file leaves what was typed there.
- **Drops come from Rust.** Tauri takes file drops before the webview sees them, so there are no HTML drop events with files.
  `onFileDrag` passes on Rust's `file-drag` event (over, drop or leave, with the point in page pixels and no file names); the
  field lights up (`.st-key-drop[data-over="true"]`) while the point is over it, and a drop on it asks Rust for the file Rust
  kept from the system's drop. A drop anywhere else is ignored. The fixture and the no-backend adapter send no drags.
- **Errors under the field.** A refusal shows as `.st-key-error` (`role="alert"`) between the field and its buttons; the box is
  marked invalid only when the pasted text was refused, not a file.

## What's new dialog (design-polish, 2026-12-04)

- **Sections.** `shell/WhatsNewDialog.tsx` reads `ReleaseNotes.sections` (generated binding; optional, left out when empty). With sections it draws each as `section.wn-sec` with an `h3.wn-sec-h` title over a `ul.wn-list`; without them one flat `ul.wn-list` of `changes`. Every list keeps `data-row="notes-changes"` and the summary `data-row="notes-summary"`. The notes are English, so the summary, the headings and the lists carry `lang="en" dir="ltr"`: in an Arabic or Hebrew app they stay left-to-right and their full stops stay at the end. List items and sections are keyed by index and text, so two identical lines never collide. Styles are the `.wn-*` rules at the end of `styles/overlay-dialogs.css`: amber dots drawn by `li::before`, 16px indent, 8px between items, 16px between sections, the heading 600 12px in `--c-text-3` (on TV `--tv-body` x 0.8). `.wn-dialog .dialog-body` sets `overflow-wrap: anywhere`, so a long unbroken word in the summary, a heading or a change wraps instead of scrolling the dialog sideways.
- **Empty parts.** An empty summary, an empty change list, a section without changes and an empty date (no kicker) are not drawn. Notes with nothing at all show one line, "This version has no release notes." (`data-row="notes-empty"`; the same sentence Rust uses on the update row, one wording since round 8), so a manifest whose notes were trimmed to nothing never opens a blank dialog. The scroll helpers find the body from whichever of these is drawn (a callback ref). Settings' Update skips the dialog when `UpdateView.notes` is null (Rust sends none for notes with no summary, change or section) and installs at once (round 7, 2026-12-04). Settings > About's "What's new in this version" opens `AboutSection.notes`, this build's own compiled-in notes, never `UpdateView.notes` (the newer version's, shown before Update) and not `getWhatsNew` (once after an update only); with no notes compiled in it shows the same sentence as a toast (round 8).
- **Bottom fade.** The body fades out at the bottom only while more is below: a scroll listener and a `ResizeObserver` on the body and its children toggle `data-more` on `.dialog-body`, and the mask applies only to `[data-more]`.
- **Arrows and the D-pad.** While the dialog is the top dialog and its body overflows and is not at that end, ArrowUp/ArrowDown (a capture listener on `window`, `preventDefault`) and the pad's up/down (`usePadAction` with `overLayers` and `first`, returning true) scroll the body by 60% of its height, smoothly unless reduced motion is asked for. Focus stays on Close. At either end, or when the body fits, the key or button falls through to the normal focus movement, so A, B and focus behave as in any other dialog. The right stick still scrolls the body through `padActions.scrollBy`.
- **Dialog height under zoom.** `html { zoom: var(--ui-zoom) }` scales `vh` lengths too, so `.dialog` caps at `100vh / var(--ui-zoom, 1) - 32px` (the phone sheet at `92dvh` and `100dvh - 24px`, each divided the same way). On TV every dialog also clears the controller bar: `tv-floor.css` caps `.dialog-backdrop > .dialog` at `100vh / var(--ui-zoom, 1) - 2 * (var(--tv-bar-h) + var(--tv-vsafe))`.
- **Preview.** In `npm run dev` without Tauri, `?whatsnew=1` makes the settings fixture's `getWhatsNew` return a sectioned 0.1.1-like sample (dev sample text, not shipped notes) and `?whatsnew=flat` the same changes without sections. Release notes themselves live in `release-notes/<version>.json` (format in `src-tauri/README.md`, "Updates").

## Theme packs with their own effect

A pack's `effect` is any short lowercase name. This build carries only the moths; a theme whose effect it does not
have shows its colours and styling with no moving effect. Refusing such a pack left a buyer on Night.

## Shell performance (2026-12-09)

- **Live status holds still while the clock runs.** The backend computes `played_secs` at read time, so every 4 s poll of a running session returned a different payload, and `LiveProvider` used to publish a new value each time. That re-rendered `Shell` and everything under it. The pill (`Header.LiveSlot`) and the clock already count up locally from `fetchedAt`, so `stillSame` (`shell/liveState.ts`) keeps the previous value when only `played_secs` moved, and moved by no more than `LIVE_DRIFT_SECS` (2 s) away from `previous + elapsed`. A pause, a different game or a clock that jumped (sleep, an edit) still publishes at once. `LiveProvider` also listens to `onLiveChanged`, so Pause and Resume, the tray and a newly detected game show up at once instead of on the next poll. `Shell` reads only `useLiveFlags()` (`hasLive`, `paused`), a separate memoized context.
- **Inbox hooks live in leaves.** `Shell` used to run some 20 inbox and side-effect hooks itself, so any of their state updates re-rendered the whole frame. They now run in `ShellEffects`, which renders nothing and is the last child of `.m-shell` (so their pad bindings still register after the screens', as before). The two that draw something, `useDeviceInbox` (decision sheet) and `useUpdateInbox` (sync compatibility strip), run in `InboxBanners`, in the same place in the banner slot.
- **One settings fetch per revision.** `SyncProvider`, `useDeviceInbox` and `useConnectorInbox` each need part of `getSettingsView()`. `sharedSettingsView(api, revision)` (`shell/sharedSettingsView.ts`) hands every caller of one revision the same in-flight request and forgets it when it settles. Timed polls still fetch fresh. State updates go through `sameJson`, so an unchanged answer keeps the old array or object and nothing re-renders.
- **Unmatched and choice inbox reloads.** `ShellProvider` already bumps `revision` on a new day, so these two hooks no longer listen to `onDayChanged` themselves. They reload when the inbox opens (false to true), not when it closes. Both are newest-wins.
- **Library search.** `DesktopLibrary` filters with `useDeferredValue(filters.query)`, so typing stays instant on a 1,000-game library and the grid follows a frame later. `slips` (`screens/library/filtering.ts`, restricted Damerau-Levenshtein) gives up as soon as the length gap is more than the allowed slips, and reuses one module-level `Uint32Array` with three rows (the transposition step reads two rows back). Results match the old version (randomized old-vs-new test plus `text_parity.json`).
- **`sameView`** returns early on identity, and returns false without serializing when two plain objects have different key sets or two arrays have different lengths. Anything else (including `toJSON` and `Date` values) still goes through the full JSON comparison, so the answer never changes.
- The A-Z scrubber (`CoverGrid`, `TvGrid`) builds its name list once per tile list, not on every pointer move.
- **Newest-wins everywhere a view can be edited.** `useYearData.edit`, `useSettings` and `useGameCard` use the issued/applied counters from `useLibraryData`. An edit or a newer read marks itself applied, so an older read still on its way is dropped. Year compares the default query field by field (`sameQuery`), not by reference.
- **A Plan change forgets Library and Year.** `useTonightData.mutate` calls `forgetMatching` (`shell/viewCache.ts`) for `library` and `year:*`, so going there next never shows the pre-change view first. Unlike `forgetViews`, it keeps the other cached views and every scroll position, and a prefetch still on its way cannot put a forgotten view back.
- `useWindowed` drops its window when the list gets short enough to stop windowing, so an old slice cannot come back when it grows again. Settings works out a sync deep link once, when it opens, instead of setting state while it renders, and draws nothing on a phone while it sends you to the You page.

## UX ideas (approved 2026-12-09)

- **Sync problems in Notifications.** `useDeviceInbox` turns `SyncStatusView.last_problems` into one item that
  stays until a sync goes through; each problem is a row (`InboxItem.rows`) with its own next step.
  `shell/useSyncFix.ts` runs a step the same way from the bell and from Settings › Sync status (pick the folder,
  ask the device to send again, sync again, sign in to Drive, or open pairing through `wantSection("pair")`).
  Sync status shows the failures of this session's Sync now, else the kept ones. The kept record is Rust's
  (`src-tauri/README.md`, "The last sync's problems stay"); it overlaps audit S3, fixed separately.
- **Recent changes.** Every toast with Undo also lands in `shell/recentChangesState.ts` (the newest five, in memory),
  shown under Notifications with how long ago and Undo. Undo there takes back that change only; the toast's own
  Undo removes the row. `useKeepShownTokens` (mounted in `ShellEffects`) tells Rust which tokens the list shows, so a
  full undo store never drops them. The rows don't count toward the bell. A "Ctrl+Z undoes the newest" hint
  belongs in the header once keyboard Undo (audit C1) is in this branch.
- **Game search box.** `dialogs/GamePicker.tsx` is a combobox over the palette's search (`useGameTiles` plus
  `matchesQuery`, one typo allowed). Log missed play keeps its Recent strip above it; Stats › Sessions › Move uses
  it too. TV keeps the native list, which the pad moves through.
- **Day sheet.** On a days strip each dot is a button (`data-day`); the strip is one Tab stop (today, else the
  last day), arrows and Home/End move (the same roving stop every Stats column uses, with its peek line), Enter or a tap opens `screens/year/DaySheet.tsx`, which reads
  `getDaySessions` and edits through the same `Timeline` as Stats › Sessions. It reads the day again after any
  change (the shell revision).
- **Time-left source chip.** `components/TimeSource.tsx` shows `TimeBasis.label` from moth-core
  (`time_basis.rs`): always the hours, the length that counts and the source ("45h main + extras ·
  HowLongToBeat"). Queue rows and cards and Library tiles and list rows show it; the game card does not (it is
  being redesigned). In the Library list it sits under the meta line and wraps inside the 176px column, so it
  never runs past the row's edge; phone tiles hide it with the meta line.
