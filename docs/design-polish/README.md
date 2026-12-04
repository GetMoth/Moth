# Design worker: v24 comparison and polish

Two workers build Moth side by side. This file is the design worker's brief and the contract between them.
The **features worker** (session backlogapp-4f, "merger") owns behaviour and data and controls the merge. The **design worker**
owns how the app looks and is laid out. Nenad decides anything either of them cannot.

## Read this first: rounds 1-34 in two minutes

**What changed (UI only, `design-polish` branch)**
- Panels: drag holds 60 fps, open and close are frame-throttled, edge-drag resize is back (3-12 columns, saved per panel, Reset layout clears it), panels animate their size.
- Year: This month, This year and All time share one layout; All time is a year strip of wide cards; a dedicated Rewinds button; phone opens on This year with the glance tiles first.
- Game card: v24 header on a blurred copy of the cover, tinted stat plate, stat values no longer truncate on phone.
- Tonight: offline Tonight matches v24; phone pull-down search (2e); Log play and Timer open as bottom sheets on phone; skeleton rows while the first load runs.
- Library: phone layout follows 4a (three covers across, A-Z scrubber); select several (long-press a cover); TV shelves now show v24's status band (split bar and legend).
- TV: Remove from your Library confirm with A and B glyphs; Settings has a last group, Controller map (two columns, per-button text, four glyph sets, "From the desktop layout", "Focus"), all copy taken from the v24 markup.
- Phone Log sheet: Save button reads "Save 1h on Switch"; Log dialog pairs Where and Counts as, so Counts as no longer falls below the fold on desktop.
- Settings: the group list is one tab stop with arrow keys; empty-library copy and other user-facing text live in Rust texts.
- Wording: alerts and dialogs say what each button does; Needs you fits the phone width.
- Checks: `scripts/visual/run.mjs` audits 21 scenes at desktop, ultrawide, phone, phone360, phone320, zoom150, zoom200, deck and tv, plus the Windows sizes (win1366, win1920) and Deck in desktop layout (deckdesk). Full vitest, tsc and eslint are green on every push.

**Kept on purpose (not in v24, so never dropped)**
- Extra controls and panels the app gained after v24, the Installed chip, Add game, status dots, real cover art, the existing "Log a session" copy, the third TV Remove button (Not a game), the Support link left empty by decision.
- Dark only (`data-style="lamp"`); no light theme. New pieces use the lamp tokens and honour `data-perf` and reduced motion.

**Queued for Nenad (a decision, or Rust)**
- Phone Log sheet order (v24: Game thumbnails, Device, How long, When; ours has a Game select and Day first). Recommended default: follow v24, behind the shared Log dialog.
- TV 1d Tonight while recording: v24 has compact pick rows with LT/RT on the time chips and Up next right under the hero; ours has tall pick cards, so Up next falls below the fold.
- Desktop Settings: v24 shows one column of groups; ours keeps the left group rail.
- The Year button label ("Play August's Rewind").
- Not built: Play on PC, the live-on-another-device hero, Worth noting (and Also played lately, More on your wishlist, Move it up), TV Fastest finish, the phone You extras (7b-7d), Needs you as its own page with icon cards (7a), the Balatro hero layout, a two-column list inside an expanded panel from 760px.
- Android-native frames (8a-8f, 9a, 9b, 10a) cannot be checked in a browser; real-device Windows and Android checks are still to do.

**Known audit exceptions**
- `rewind-player` at every desktop-width size, deck and tv: the 88px chapter number `span.rwa-stat-n` uses the identity violet `#8f6bff` (5:1 on `#100e1a`, large text) and trips the "darker than #b4aecb" floor. Left as is.
- TV 1b's "Resting / Focused / Live / In the dark" focus legend is not drawn (the five rules are).

The round-by-round detail follows.
## Source of truth, in order

1. `design_handoff_moth_v24/` (`Moth App v24.dc.html`, `Moth Phone v24.dc.html`, `Moth TV v24.dc.html`, `README.md`, `screenshots/`).
   It overrides v20/v21/v22 and `VISION.md`.
2. Where v24 draws nothing (the app has more features than v24): follow the **main version's** existing look, and make it match
   the v24 panels, tokens and spacing. Same pattern for the same kind of thing, on every page.
3. `app/README.md` ("v24 polish for what v24 does not draw") for the decisions already taken.
4. `DESIGN.md` and `AGENTS.md` for the binding architecture rules.

When v24 is unclear or contradicts the repo: ask Nenad one question at a time, then offer to remember the answer.

## Who owns what

| Design worker | Features worker |
|---|---|
| `app/src/styles/*.css`, design tokens | `moth-core/`, `src-tauri/`, `worker/`, `website/` |
| Markup, class names and layout in `.tsx` (presentation only) | `app/src/api/*`, fixtures, data shaping, hooks, state |
| Spacing, type, colour, icons, empty/loading states, motion | New features, new data, new panels' content and tests of behaviour |
| Screenshot comparison, the comparison log | Merging, installs, the review loop with reviewer session e7 |
| Presentation tests (snapshots, class/role queries) it breaks | `review/slices.txt` (tell reviewer e7 first) |

Shared files (`components/PanelGrid.tsx`, `components/PanelParts.tsx`, `styles/panels.css`): the design worker may edit
styling; any change to behaviour (drag, expand, order, sizing) goes to the features worker. If you must touch the other side's files,
make the smallest change and say so in the handoff note.

## Git

- Own worktree and branch: `git worktree add ../moth-design -b design-polish merge-main`.
- Commit small, push `origin design-polish`. Never push to `main` or `merge-main`; never force-push.
- Before a handoff: rebase on the latest `merge-main`, run the gate, then add a handoff note below. The features worker merges.
- Commit trailers: `Co-Authored-By: <your model> <noreply@anthropic.com>` and the `Claude-Session:` line for your session.
- Never run `moth-update` / `scripts/update.sh`, never flip repo visibility. Nenad runs `/code-review` and `/security-review`.

## Rules

- One panel system everywhere: 12-column grid, `--pn-gap: 16px`, panel padding `clamp(16px, 2vw, 24px)`, 16px radius, 15px/600 titles.
  No page invents its own gap, radius, heading size or card style. If a page needs an exception, record why here first.
- Secondary text no darker than `#b4aecb`. Night theme only. Fonts Unbounded / Instrument Sans / Geist Mono, Phosphor 2.1.1 icons, all bundled
  (no CDN).
- Interactions follow the prototype: click a panel to expand, drag the handle or arrow keys to reorder, FLIP 240ms `cubic-bezier(.2,.7,.2,1)`,
  respect `prefers-reduced-motion`.
- Everything must work with a gamepad (focus ring, no hover-only actions) and at phone width (16px gutter, no horizontal scroll).
- Comments go in READMEs, not in code. Pure logic is never written in TypeScript (`moth-core` only); the frontend reaches data only
  through `app/src/api/MothApi.ts`.
- Keep at least 15 GB RAM free: one heavy cargo or npm job at a time, `--test-threads=3`, at most 3 subagents.

## Scope: every visual aspect, every version

Matching v24 is the floor, not the goal. The worker also **looks for improvements** (hierarchy, rhythm, density, alignment, polish,
delight) and proposes or makes them where they raise the look without breaking v24 or the brand. Anything bigger than a polish change
(a new layout, a removed element) is logged `ask` for Nenad.

Aspects covered, all the time: layout, spacing, type, colour, contrast, icons, covers and artwork, shadows and elevation, focus and
hover states, empty/loading/error states, copy fit (long names, translations, large numbers), and **animation**: panel expand and FLIP,
drag lift and settle, tab and dialog transitions, list and number changes, hero and rewind motion, loading shimmer, toasts,
focus movement on gamepad. Motion has one vocabulary (durations and easings in `app/README.md`; 240ms `cubic-bezier(.2,.7,.2,1)` for layout
moves), is always cancellable and honours `prefers-reduced-motion`.

Versions covered, each with its own screenshots and rows in the comparison log: Linux desktop, Windows desktop, Android phone, Steam Deck /
handheld (1280x800 controller), TV (1920x1080), and the website in `website/` where it shares the brand.

**States and onboarding stay in step with the app, constantly.** First run (stores, other sources, folder pairing), pairing, sync status,
"needs your decision", problems and repair, send report, connector states, small notices, settings, empty and error copy, installer and store
art: every one is audited, compared with its brief in `design/` (written for Claude Design) and any approved handoff, and brought to the same
panel system, tokens and motion as the main screens. Whenever the features worker adds or changes a screen or state, it lists it in the
handoff channel below; the design worker adds it to the audit and the comparison log in the next round and makes it match. A state with no
drawing is styled from the nearest drawn one, never left in a different look.

## The loop

The worker does not stop after one pass. It runs rounds until two consecutive rounds are clean, like the code review loop in
`review/PROTOCOL.md`.

**One round**

1. **Audit.** Run the visual audit (below) on every screen and platform, then compare each live screen with its
   `design_handoff_moth_v24/screenshots/<platform>/NN-name-N.jpg` (or, where v24 draws nothing, with the main version's look).
   Measure rather than eyeball.
2. **Review.** Spawn one fresh reviewer subagent (strongest model, effort `xhigh`; never reuse a reviewer between rounds) with the
   screenshots, the audit output, the handoff and this README. It reports findings only: visual bugs, deviations from v24, inconsistencies
   between pages and platforms, brand and contrast problems, states nobody drew, onboarding and state screens that have drifted from the
   main look, animation that is missing, janky or inconsistent, and improvements worth making. It must not repeat settled rows in the comparison log.
3. **Triage.** Each finding gets a verdict in the round log: `fixed`, `kept (reason)`, `won't-fix (reason)` or `ask` (Nenad). Check
   every claim in the app before acting; reviewers are wrong sometimes.
4. **Fix.** Sonnet codes the fixes (Haiku for mechanical edits). Re-capture and re-audit the screens touched.
5. **Gate.** Typecheck, lint, tests, and the visual audit must be green, or the round is reverted.
6. **Commit** on `design-polish`, push the branch, then book the round in the log.

A round is **clean** when its fresh reviewer and the audit produce no `fixed` row and no new real visual bug. Style opinions and notes do not
dirty a round. Two consecutive clean rounds finish a screen; then hand off.

**Visual audit (the worker builds and maintains it in `scripts/visual/`)**

A Playwright script that visits every screen, tab, dialog and panel state at desktop 1440x900, phone and TV sizes, with fixture data, and
fails on:
- horizontal scroll, clipped or overflowing text, elements outside their panel, overlapping elements;
- panel gap, padding, radius or title size that differs from the tokens (`--pn-gap`, 24px padding, 16px radius, 15px/600 titles);
- text contrast below the floor (`#b4aecb` secondary on the panel background);
- missing focus ring on interactive elements, hover-only actions, tap targets under 36px;
- a panel that cannot expand, collapse or reorder (click, keyboard, drag), or that jumps instead of animating;
- empty, loading and error states that show raw text, `undefined`, `NaN` or a blank panel;
- console errors and failed font or icon loads (everything must be bundled).

It also saves a screenshot per screen, named like the handoff file it pairs with, to the scratchpad, plus a side-by-side image for
each pair so the reviewer can look at both. Real bugs the audit finds get a regression check added to it, so they stay fixed.

**Between rounds**

- The comparison log table below is the state: one row per screen and platform.
- Rebase on `merge-main` before each round so features-worker changes are in the audit.
- If a round needs data or behaviour that does not exist, log `ask` and move on; do not fake it.

## Method details

1. **Capture.** The dev server runs at `http://127.0.0.1:1420/` (do not kill or restart the features worker's server; use another port for
   your own). Playwright at the handoff viewports. Dismiss the Epic dialog with "Decide later". Screenshots go to the scratchpad, never the
   repo root.
2. **Classify** each difference: fix (match v24), keep (the app has more than v24; make it consistent with main's look) or ask (Nenad).
3. **Before every commit:** `npm --prefix app run typecheck && npm --prefix app run lint && npm --prefix app test`, and
   `repowise get_health` / `get_risk` on the files touched.
4. **Log** in the tables below. Do not leave screenshots or `.playwright-mcp` files in the repo.

## Comparison log

One row per screen and platform. Status: `matches`, `fixed`, `kept (reason)`, `ask`, `open`.

| Screen | Platform | v24 reference | Status | Notes |
|---|---|---|---|---|
| Tonight | desktop | 01-tonight-1..6 | kept (compared 2026-10-31) | Measured at 1440x900: panel gap 16, radius 16, padding 24, titles 15/600, hero and Up next layout match. Live has more than v24 (Remove session, 12-nights chip, Something else tonight?, Untracked play), kept in panel style. Missing, needs data from the features worker: Worth noting, Also played lately, More on your wishlist. Motion not yet compared. |
| Library, filters | desktop | 02-04 | open | only polished, not compared |
| Year: Overview, Time, Games, Collection | desktop | 10-14 | open | Overview and Time checked, others measured only |
| Year card (month / year / all time) | desktop | 10-year-overview | fixed | same layout for all three windows |
| Settings | desktop | 10-settings-changes brief | open | |
| Phone | phone | `screenshots/phone` | open | Games panel header gap known |
| TV | tv | `screenshots/tv` | open | Fastest-finish cover and Deck "~Xh left" rows known |
| Steam Deck / handheld | 1280x800 | brief `11-handheld-controller.md` | open | |
| Windows, Android | per platform | same as desktop / phone | open | not yet visually checked |
| First run: stores, other sources, pairing | all | briefs `01`-`03` | open | |
| Sync status, needs-your-decision, problems and repair | all | briefs `04`-`06` | open | |
| Send report, connectors, small notices | all | briefs `07`-`09` | open | |
| Empty and error copy, dialogs, toasts | all | brief `12` | open | |
| Installer and store art | desktop | brief `13` | open | |
| Motion (all screens) | all | v24 README animation section | open | catalogue and audit not started |

## Known open items (design side)

- Two-column list inside an expanded panel from 760px wide (v24 README). Needs the features worker for the measured-width sizing in `PanelGrid`.
- Phone Games panel header gap. Deck "~Xh left" rows: done, every Up next card and row prints `UpNextItem.meta`. TV "Fastest finish" tile: not in the live app at all (no such text in `app/src`, `moth-core` or `src-tauri`), so it needs a features-side view field before the cover can be drawn.
- Windows and Android visual checks.

Needs data, so it belongs to the features worker (draw the empty state, not a fake one): "Worth noting", "Also played lately",
"More on your wishlist", "Move it up".

## Round log

One row per finding: `round | screen | platform | lens | finding | verdict | commit`. Lenses: layout, spacing, type, colour, motion,
states, accessibility, consistency, improvement. A round with no `fixed` row is clean.

| Round | Screen | Platform | Lens | Finding | Verdict | Commit |
|---|---|---|---|---|---|---|
| 1 | Year Time | desktop, phone | layout | Day-by-day month labels flagged as clipped (they overflow into empty week columns by design); month bar labels had 12px gaps | kept (label overflow is intended, audit exempts it); gap 12 to 2 | a248b376 |
| 1 | Year Time | all | colour | Length-bar step 2 (`#8f6bff`) carried light text at 3.11:1 | fixed: step 2 is `#6b47e0` (4.9:1) | a248b376 |
| 1 | Year Games | phone | layout | Treemap tile hours clipped | fixed: ellipsis | a248b376 |
| 1 | Year Collection | phone | layout | "2021 release" line clipped in the wait list | fixed: ellipsis | a248b376 |
| 1 | all | phone | accessibility | Buttons, inputs, selects and tabs under 44px | fixed: 44px min under 560px (`shell.css`) | a248b376 |
| 1 | all | desktop | accessibility | Ghost buttons, grips, link buttons under 32px | fixed: 32px min | a248b376 |
| 1 | Library | desktop, phone | accessibility | Search input had no focus ring | fixed: `.lb-search:focus-within` ring | a248b376 |
| 1 | Library | all | accessibility | Select checkbox 26px and visible only on hover | fixed: 32px, always visible on `hover: none` | a248b376 |
| 1 | all | all | colour | Secondary text darker than `#b4aecb` (`#a09ab8`, `#a59fbc`, neutral-400/500 uses) | fixed: token and literals raised | 979065d3 |
| 1 | Library | tv | accessibility | A-Z jump rail letters 21px tall | ask: needs a taller rail (26 letters at 32px do not fit 1080p); kept, gamepad-driven | |
| 1 | Year charts | all | accessibility | `.yr-tile` treemap tiles under 44px on phone | kept (data cells, no smaller action) | |
| 6 | Tonight | phone | layout | Time chips not 4-up: identity-v18 `.seg` rules beat mine, "All evening" clipped | fixed: `[data-style="lamp"]` selectors, height auto; audit check `seg-overflow` added | next |
| 6 | Tonight | tv | accessibility | Focus scrolled content under top bar and prompt bar | fixed: `scroll-padding-top`, scroll margins on picks and covers | next |
| 6 | shell | desktop/phone | accessibility | Keyboard focus hidden under sticky header and log strip | fixed: `html` scroll-padding 76px top, 134px bottom with log strip | next |
| 6 | Tonight | phone | layout | Layout menu showed width controls that do nothing | fixed: hidden under 560px | next |
| 6 | Tonight | tv | layout | 720p/768p tab pill over wordmark; goal stepper smaller than plan; qmenu rows uneven | fixed | next |
| 6 | panels | all | motion | Drop settle 280ms, ignored reduced motion | fixed: 440ms, skipped when reduced | next |
| 6 | Tonight | all | behaviour | Move earlier/later disabled drops focus to body; TV chips unreachable by D-pad; fall-through to top bar; X label | sent to features worker | |
| 5 | repo | all | tooling | `app/node_modules` symlink tracked by my `git add -A` (5da59033), replaces real node_modules on checkout | fixed: untracked, ignore pattern `node_modules` | f600b556 |
| 5 | Tonight | tv | layout | `--tv-bar-h` redeclared on `.m-shell`, hid the measured bar height; observer leaked | fixed: declared on html only, bottom padding excluded, observer disconnected | next |
| 5 | Tonight | phone | layout | Time chips 333px in 326px, 32px tall | fixed: 4-column grid, 44px | next |
| 5 | Tonight | all | accessibility | Two more rings (`.yr-art` violet, `.seg-opt` 1px amber) | fixed: 2px `#ffd08c` | next |
| 5 | Tonight | desktop | motion | Opening a tall panel scrolled its title under the header | fixed: `scroll-margin-top: 76px` | next |
| 5 | Tonight | phone | layout | Idle hero left an orphan button | fixed: two-button hero is one column | next |
| 5 | Tonight | tv | accessibility | Focus ring covered stepper values | fixed: 12u gap, 56u value | next |
| 5 | Tonight | phone | spec | Up next third/fourth, not under hero (v24) | ask: panel default order | |
| 5 | Tonight | desktop | spec | Compact Last 7 nights repeats This week chart with different numbers | moot: Compact removed (panels size themselves) | 9f4e799e |
| 5 | Tonight | all | low | TV chip z-index and grip glyph, TV sizer hidden, blank tool row with mouse on phone, wide touch hover, FLIP paint order, unanimated picks height, paused-since copy (features) | open | |
| 4 | Tonight | desktop | motion | Queue rows ran a second FLIP when their panel moved (regression from cd2c2cdc) | fixed: `useFlipList` measures relative to the list | next |
| 4 | Tonight | tv | layout | Prompt bar height never accounted for | fixed: `PromptBar` writes real height to `--tv-bar-h`; fixed 24u fade | next |
| 4 | Tonight | tv | type | Plan slot labels wrapped; focus scale shifted wide title buttons; grip shown | fixed: `.tn-lane-label` auto width, no scale on titles, grip hidden | next |
| 4 | Tonight | all | layout | Pick covers lost 2:3 when text taller | fixed: `align-self: flex-start` | next |
| 4 | Tonight | all | accessibility | Two focus rings | fixed: one 2px `#ffd08c` ring in `moth-night.css` and panels | next |
| 4 | Tonight | phone | layout | Reorder mode crushed names; hero actions not two-up | fixed: tools on own row in edit mode; hero actions 2-column grid | next |
| 4 | Tonight | tv | behaviour | Prompts do not follow focus (A Pause while a pick is focused); D-pad skips picks/chips, Up from Up next title lands on cover 3 | ask: features side (`pad/prompts.ts`, spatial nav) | |
| 4 | Tonight | all | spec | Panel titles 15px here vs 17px in v24 | ask | |
| 4 | Tonight | desktop | spec | Last 7 nights rows 54px vs v24 40px (covers 28px kept for hit area); idle hero game repeated as pick 1 | ask / features | |
| 4 | Tonight | phone | layout | Five always-on tools per night row; ghost label indent; radar action alignment | open | |
| 3r | Tonight | all | motion | Up next reorder snapped (no FLIP) | fixed: `useFlipList` on queue rows and strip cards, 440ms, off when reduced or dragging, test | cd2c2cdc |
| 3r | Tonight | tv | layout | Prompt bar see-through over pick titles, 7-8 prompts on one line | fixed: solid band, prompts wrap. Fewer prompts and page bottom padding open | next |
| 3r | Tonight | tv | type | "Something else tonight?" 15px | fixed: `.pn-title` in TV floor | next |
| 3r | Tonight | phone | layout | Radar and untracked actions squeeze names to 4 letters | fixed: action on its own row under 560px | next |
| 3r | Year | all | accessibility | Merge checkbox native grey square, 20x36 hit area | fixed: styled 18px box, 44px target on phone | next |
| 3r | Tonight | all | layout | Top games bars misaligned; nights columns fractional; three focus ring colours | fixed: value min-width, `240px 76px 1fr`, one amber ring | next |
| 3r | Tonight | tv | layout | Up next and Your plan still use `.tn-section-head`; hint says Reorder on gamepad; slot labels wrap | open | |
| 3r | Tonight | all | motion | Picks reorder on time chip, This week bars, tool pill over Done date, cover hit areas under 44px | open | |
| 3r | audit | tool | tooling | Random dialog blocks panel click | fixed: audit presses Escape on dialogs first | next |
| 3 | Tonight | all | motion | Opened panel repacked off screen without scrolling | fixed: `scrollIntoView` nearest after open (smooth, instant when reduced), test | next |
| 3 | Tonight | phone | layout | Hero 691px with stacked cover (v24 1c) | fixed: 104px cover beside kicker, title, clock; progress and actions full width; next panel visible on first screen | next |
| 3 | Tonight | tv | layout | Hero filled the whole first screen (v24 1d) | fixed: cover 250u, title 56u, clock 84u; picks panel now visible. Picks beside the hero still open | next |
| 3 | Library | tv | accessibility | A-Z rail letters 21px | kept (gamepad-driven, 26 letters do not fit at 32px) | |
| 2 | Tonight | phone | layout | Last 7 nights rows: covers over names, tools over time line, 48px dead space | fixed: tools in own row under 760px, no padding-bottom, covers keep 28px | next |
| 2 | Tonight | all | layout | This week list covers taller than rows (my 32/44px min on covers) | fixed: covers exempt from min sizes | next |
| 2 | Tonight | phone | type | Up next name clipped without ellipsis (inline-flex) | fixed: block | next |
| 2 | Tonight | phone | layout | Radar action and Not installed chip squeeze names | fixed: chip wraps, action no shrink | next |
| 2 | Tonight | tv | type | Panel titles and night names smaller than body | fixed: added to tv-floor body size | next |
| 2 | Tonight | all | layout | Done column 64px fixed; picks leave empty 4th column; title focus ring square | fixed: minmax, auto-fit, 8px radius | next |
| 2 | Tonight | desktop | motion | Expanding a panel repacks it off-screen with no scroll | ask: needs scrollIntoView in PanelGrid FLIP [add, block nearest] | |
| 2 | Tonight | tv, phone | layout | Hero much taller than v24 (TV hero only on first screen; phone 691px with stacked cover) | ask: restructure hero to v24 1d/1c [do it next round] | |
| 2 | Tonight | all | motion | Up next reorder snaps, no FLIP | open: add queue-row FLIP next round | |

## Handoff notes

Newest first. Format: date, branch and commit, what changed, files that touch the other side, what was verified, what needs a decision.

2026-11-01, `design-polish` `a248b376`: **Visual audit tool and round 1.** `scripts/visual` (run with `. scripts/visual/env.sh`, see its README) scans every main screen at desktop, ultrawide, phone and TV for overflow, clipped or raw text, tap targets, contrast, secondary text darker than `#b4aecb`, fonts, panel gap and overlaps, console errors, external requests, focus rings and panel expand and resize. After round 1 every cell is clean except the TV A-Z rail (`ask` below). CSS only, no TS, no data, no API changes. Secondary text token `--color-neutral-400` is now `#b4aecb`. Phone: 44px minimum for buttons, inputs, selects and tabs under 560px; desktop: 32px. Verified: typecheck, lint, full vitest (1903 pass). Needs a decision (ask, default in brackets): the TV A-Z letter rail is 21px tall because 26 letters at 32px would not fit in 1080p [keep, it is gamepad-driven].

(Superseded by the automatic-panels handoff below: no PanelSizer, PanelEdge or Compact any more.) 2026-10-31, `design-polish`: **Panel width and compact are now separate (replaces the s/m/l/c note below).** Storage `size` per id is `{span?, compact?}` (old letters migrate: s=4, m=6, l=12, c=12+compact; bad values ignored). Spans 3/4/6/8/9/12, plus 2 at 1800px and up; a saved span is never stretched and `pack()` fits as many per row as fit; no saved span behaves as before; under 560px one column. `PanelSizer` is now a layout row (narrower/wider, Compact, reset) and `PanelEdge` is a pointer-only right-edge drag handle snapping to the steps. `usePanel` frame: `span`, `spans`, `setSpan`, `setCompact`, `reset`, `edge`; `Grid` context: `layoutOf`, `setLayout`, `edge`, `spans` (replaces `sizeOf`, `resize`, `custom`). Ultrawide: the only cap found was `mainMax` in `app/src/shell/layout.ts` (min(2800px, 92%) from 1800px up); it is now 92% of the viewport with no 2800px stop, test in `shell/tv.test.tsx` updated (heads-up: this is a TS file, not a style, because the shell sets `--main-max` inline). Verified: typecheck, lint, vitest; browser check below.

(Superseded by the automatic-panels handoff below: no PanelSizer, PanelEdge or Compact any more.) 2026-10-31, `design-polish`: **PanelGrid behaviour changed (review before merge).** (1) Storage gains `size` beside `ord` (old shape still loads). (2) New size control per panel (`PanelSizer` in `PanelHead`) cycles s/m/l, plus `c` (slim) for panels that pass `compactable` to `usePanel`; saved per tab. (3) Per-panel reset and a per-tab "Reset layout" (clears order and sizes). (4) FLIP animates width/height too. (5) `usePanel(id, fallback, compactable=false)` and the `Grid` context gain `sizeOf`, `resize`, `custom`. Click-to-expand, drag and arrow keys are unchanged. Compact render so far: Last 7 nights only (`Nights.tsx`); Year tabs and other long panels not done. No defaults changed. Verified: typecheck, lint, vitest (components and tonight; full suite green before the compact step), browser check on Tonight. Needs a decision: which other panels get a compact render.

Features worker to design worker: after every merge into `merge-main`, add a line here for each screen, state, dialog or copy
change (`date | commit | what changed | where`). The design worker clears each line when it is in the audit and the comparison log.

2026-10-31, `design-polish`: `PanelGrid.tsx` FLIP effect now also animates width and height when a panel's span changes (expand, collapse, repack), not only its position, so panels rescale instead of snapping. Touches a shared file (motion only, no change to drag, order or sizing). Verified: typecheck, lint, PanelGrid tests; not yet checked in the browser. Decision for Nenad / features worker: user-chosen panel sizes (a size control per panel, saved per tab beside the order) is behaviour, so it is not built; today only expand/collapse resizes.

### Handoff: automatic panels (9f4e799e and follow-up)

Nenad: panels were not snappy, resizing must be automatic, Your Rewinds was obscure, the watching note unnecessary, All time needs a year-by-year panel. Done: Layout menu, edge resize and Compact removed; stored state is only the order; FLIP 240ms (also `useFlipList`); Your Rewinds sits beside Rewind on the Year card; `watching_note` no longer rendered (still in the binding and Rust: features worker may drop it); Overview heading follows the strip ("Your years, year by year" when cells are years); ultrawide tier (3/4/6 columns from 1800px); collapsed charts top-align; audit checks that every panel row fills the grid.

## Round 13 (user: All time overview, drag speed, Rewinds, game card)

- All-time Overview: year tiles are wide cards with the year's top game art behind and a "Pick a year to open its chapter." line, so the strip reads like This year and This month.
- Rewinds: a dedicated "Rewinds" button in the Year toolbar on desktop (card button stays for phone and TV pad).
- Drag: pointer moves are frame-throttled, the dragged panel's base position is measured once per swap, hit testing uses `elementsFromPoint` (no style writes), the order is saved on drop, and window resize repacks without a React render. Edge scroll continues while the pointer rests at an edge.
- Game card: the header sits on a blurred, faded copy of the cover; stats get a tinted plate.

## Round 14 (user: resize missing, All time strip, offline Tonight)

- Resize restored as a direct edge drag (3-12 columns, Shift+Arrow on the grip, saved per panel, Reset layout clears it). Rule added: polish never removes a control the user did not ask to drop.
- All-time year tiles are capped at 320px. The strip itself still shows years only; month cells over the whole history and week cells for This month were requested from the features worker.
- Measured in the dev build (headless, 1440x900): drag holds 60 fps (p95 16.7 ms); panel open/close about 65 ms past two frames; tab switch 180-330 ms (script 66-120 ms, the rest style and paint). Offline Tonight matches the v24 banner and layout; covers fall back to generated art without a network.

## Round 15 (UX reviewer, 20 findings)

- Done: Needs-you actions are always labelled buttons (no gold/plain check pair); the dialog action row stays visible while the body scrolls; "Spread evenly" is now "Reset to suggested" (it resets rows, it does not spread); the game card has the v24 Achievements tab (frame 32: progress, rarity bands, three highlights; the earlier "three tabs" tests were v20 and are updated); card extra action is a labelled "Log time" button; the weekly reminder uses the alarm icon with a click-worded title; section and Year panel headings are 17px; the resize edge shows only on hover; Settings export rows are bordered cards; Library Status filters carry the status dots; the live pill shows the full game name (ellipsis, title); queue lines read "start · after Game"; an empty Year Overview shows a line and "Add missed time".
- Sent to the features worker: GOG/Epic "Pause syncing" wording, Steam `key_saved`, Devices `ok`, card status "Recording now", lost-play inbox actions, "Fix in Year" target, Collection/Platforms wording.
- Kept on purpose: the caret on a collapsed chart (it is the only way to show its body without opening the panel).
- Still open: Period control on every Year tab, "Last 7 nights" range vs Mon-Sun, Records/Comebacks into the panel grid, panel hint line, About links.

## Round 16 (design worker, after the perf review)

- Done: Year period control (This month / This year / All time) on every tab, because every tab is windowed by it; Records and Comebacks are draggable panels in the Games grid and the "More about your games" heading is gone; the Year strip shows weeks (Month), months (Year) and years (All time) with one cell design (`MonthPicker.tsx`, `year.css`); Settings > About links are bordered rows with an arrow (CSS plus one icon); the Needs-you count ignores note-only items (`info`); Saved Steam key and Devices `ok` states; `ScreenView` is memoised with stable callbacks; the Year wall, the PanelGrid FLIP loop and the stores bar skip off-screen or blur work (perf review findings 7, 8, 10 and the two low-risk ones).
- Closed without a change: the "Click a panel to see everything in it ... Drag to reorder" hint line is not in the code any more (the grip carries "Drag to reorder" as its label and title), so there is nothing to move.
- Handoff notes for TV (keep `design_handoff_moth_v24/Moth TV v24.dc.html` in step): the card has four tabs (Overview, Sessions, Achievements, Details) and its extra action reads "Log missed time" on TV (the desktop and phone label is "Log time"); `.pn-title` is 15px in the TV floor and 17px elsewhere; the Needs-you actions are labelled buttons, and pad focus on them is not yet audited; the Year period control sits in the toolbar and is a D-pad stop, the tab list is not; the Rewinds toolbar button is hidden on TV, so the card button is the TV route; the Year strip's week cells (Month window) are display-only and take no focus.
- Still open: TV and pad focus on the labelled inbox buttons; the "Use the suggested days" label; lost-play "Got it" action (needs a dismiss API); perf findings 1 to 6, 9, 11 to 14 in the reviewer's list; Windows, Android and Deck visual checks; the leftover feeds (Worth noting, Also played lately, More on your wishlist, Move it up) as empty states.
- Feed rows from the v24 Tonight depth lists ("Also played lately", "More on your wishlist", "Worth noting", "Move it up") are not drawable yet: `TonightView` has no notes, lately or extra wishlist rows, and an empty state with no data behind it would be a fake. Requested from the features worker: `RadarView.more` (wishlist rows beyond the radar items), `TonightView.lately` (games played in the last 14 days not in the notes) and `TonightView.notes`. The expanded Week panel already shows its list through `PanelList`, which the new rows will reuse.
- Windows and Android: the app uses the desktop layout and the phone layout there, which the audit covers at 1440x900 and 390x844; what a real Windows webview or Android WebView does differently (font smoothing, safe-area insets, back gesture) needs a device and is not checkable headless.

## Round 17 (design worker)

- Year Taste: "Waiting in your backlog" is a panel in the Taste grid (same head and lead as Genre mix); the other Year tabs are panel grids, but the Taste hero and the Collection summary still sit above the grid as plain blocks (v24 has them as panels "Your taste" and "Your collection"; open).
- Game card: Pause takes its own row on desktop and phone, so Up next, Log time and `···` stay together (v24 frame 30).
- TV: the Needs-you action buttons are labelled, so they size to their text; the old fixed square width clipped the label. Pad focus on them is still not driven with a real pad; the new `inbox` audit scene (opens the bell) scans the panel at desktop and TV and is clean.
- Not done on purpose: `coverImage()` keeps the placeholder layer under the real cover, since dropping it would lose the fallback while a cover loads or fails.
- Reviewer round (static, 11 findings). Fixed: Records and Comebacks are size "m" side by side (v24 frame 12); Achievements text joins the TV size floor; the dashed partial-week marker now shows (the cell has no border, so it is drawn with a border and no inset shadow). Open, for the features side (Rust): the Week panel's "Also played lately" repeats games already in "Top games this week" (`lately_view` should skip them and label the span "last 2 weeks"); Picks and Release radar need Rust empty-state lines. Open, design: caret on chart panels only; the early-month "Pick a cell to open its chapter." hint is TS-owned copy.
- Fixed after the review: on TV the D-pad now steps between the cover buttons inside a Genre mix, Stores or Era tile (`stepChart` leaves it to normal movement when focus is on a button), and chart stops are `role="group"` so the covers stay visible to screen readers.
- Fixed after the review: `PanelList` rows are whole-row buttons (a 44px phone and TV-floor target, not a 24px cover) and take `max` (Week top games 3 collapsed / 6 open; lately and wishlist 2 / 6), so Tonight is shorter.
- Fixed after the review: the Taste hero and the Collection summary are panels ("Your taste", "Your collection", size l) inside their tab grid, as in v24 frames 13 and 16; the inner card lost its own border so the panel is not a card in a card.
- Perf: the Year month cells and "Where the hours went" rows no longer use `filter: brightness()` on hover (it re-rasterised a cover-heavy cell each time); they use a ring highlight like the glance cards.
- Perf: `.dialog-backdrop` lost its 8px `backdrop-filter` blur (a full-screen blur re-composited under every dialog; the scrim is a little darker instead, .72 to .82). The card header blur (v24 look) and the bottom-bar blur stay.
- Copy audit: Picks renders `empty_note`; the early-month hint comes from core; the load-failure lines in Settings and Settings · Devices use `st-note` instead of a bare paragraph.

## Round 18 (frame-by-frame audit, phone first)

- Phone Tonight and Library (390px) match v24 frames 1c and 4a closely; the section order on Tonight (Week, Radar, Up next, Nights, Picks) is the same on desktop and phone and is panel-reorderable, so it was left alone. The phone hero cover is about 15% larger than v24's.
- Open, needs Rust fields (sent to backlogapp-b3): v24 frame 3a "Quick log" is a different dialog from today's "Log a session" form. It needs a `last_log` (game, device, length, when) to preselect "Same as last time · Save", recent games first for the cover strip, per-game device chips (PS5, Switch, Steam Deck, PC, Phone), length chips with a stepper, and "When" chips (Now, Earlier today, Yesterday, Pick a day). Today's dialog (`LogDialog.tsx`, `LogDialogTv.tsx`, `useLogForm.ts`) keeps every control until that view exists.
- Game card at phone width: the title is 26px (v24 frame 5a is small, 32px wrapped to three lines) and the sheet tabs size to their labels so "Achievements" is no longer cut to "Achieve…". Open (Rust): v24 5a opens on a big total with a per-device split bar and a Sessions list with device and Recorded/Logged/Timer chips; today's phone card opens on Overview.
- Quick log (v24 frame 3a), built on the new `LogSessionView` fields: "Same as last time · Save" row (saves `last_log` as a manual entry, undoable), a recent-games cover strip (`recent`, selects the game), "When" chips (Now / Earlier today / Yesterday set the day and time, "Pick a day" focuses the Day select) and a minus/plus stepper (`step_minutes`) beside the minutes box. Every existing control stays (Game select, Day, Started at, length chips, minutes, Where, Played on, Counts as, timer). The device list in "Played on" is ordered with the game's own devices first (`GameChoice.devices`). Not done: device chips instead of the select, and the TV log dialog (`LogDialogTv`) is unchanged.
- Quick log, second pass: "Played on" is a wrapping row of device chips with icons (the game's own devices first), replacing the select (same choice, same values). The TV log dialog (`LogDialogTv`) follows the new flow: recent games fill the game chips, the step comes from `step_minutes`, there is a "Played on" chip row, and a "Same as last time: <game>, <length>" button sits with Save and Cancel so the D-pad reaches it. Two tests added.
- Year at phone width: the month card no longer fills the screen (the avatar and name row is hidden on phones, since the top-bar avatar already shows it; the hours figure is 64px and the cover fan is 80%), so the tab row comes into view sooner (v24 frame 6o). Not done: v24's compact "tiles" Overview and its bottom bar are structural (open).
- Phone "You" (v24 frames 7a-7d) exists already (`screens/you/You.tsx`: profile card, Needs you, Your Rewinds, Public page, Settings) and matches the structure. Missing against v24, needs Rust: the sync line on the profile card ("Synced 2 min ago with ..."), "Devices · hours this month" (hours and recording mode per device) and the this-phone usage-access row. Held until Nenad answers the navigation question. The audit has a 360px (`phone360`) and a Deck-sized (`deck`, 1280x800 TV mode; the real Deck flag comes from platform hints, so this is a proxy) size, and the `inbox` scene opens the You page on phones.

## Round 19 (accessibility, stress, pad, error copy)

- Accessibility: the visual audit gained a `no-name` check (every button, link, field, tab, radio, switch needs an accessible name). Desktop, TV and phone are clean across all 12 scenes, together with the existing contrast, dim-text and focus-ring checks.
- Reduced motion: `base.css` forces `animation-duration: 0.01ms` and `transition: none` on everything, so the per-file keyframes in shell, components, rewind, fx, tonight and settings are covered. The FLIP and swarm code use `useReducedMotion`.
- TV pad: new test that B closes the Log dialog and focus returns to the control that opened it. Other dialogs rely on the generic Dialog focus-return test.
- Leftovers: stress states (200 games, 40-character names, 999h, 5-digit appids) and the offline copy sweep for every screen are not yet audited; there is no Rewinds audit scene.
- Stress: `.cd-name` (game card title) now breaks unbroken long names (`overflow-wrap: anywhere`); library and Quick log names already ellipsize. CSS-only, so no unit test; the other name classes are still to be swept with a 200-game fixture.
- Error copy: Rewind's load failure is now an alert; Tonight's is the shared `LoadFailed` (alert + Retry) like Year and Library. Card, Library, Year, Settings and Sync already announce failures. Not yet checked: Inbox/You and each dialog's own save-failure line.
- Stress (200 games, `?games=200&stress=1`): Library covers and list at desktop and phone have no horizontal scroll and long names ellipsize. A 40-character device name in the Log dialog's "Played on" chips was clipped; the chip now wraps (needed `white-space: normal` on the span, since `.dg-log .seg-opt span` forced nowrap). CSS only; checked by screenshot at 390px. `?stress=1` is a DEV-only fixture switch (two very long tile names).
- TV pad: `DialogsTvBack.test.tsx` opens swap, add, shortcuts, send-report, same, art, how and winsupport, presses B, and checks the dialog closes with focus back on the opener. All pass without changes. Not covered (they need launch/inbox data in the fixture): start, umu, wontstart, place, unmatched, remember, sent-report, remoteplay.
- Leftovers: Year 999h and 5-digit appid in Tonight were not rendered with a stress fixture; Rewinds has no audit scene; offline copy of Inbox/You and per-dialog save failures not swept.
- Save failures: new `DialogError` (`role="alert"`, `.dg-error`) at the foot of the Log (desktop and TV), Start and Remember dialogs, and RemotePlay (no new test there); `useUndoable` takes an optional `onError` so a dialog can show the failure inline instead of a toast. Dialogs that close before the action finishes (WontStart) still toast. Other dialogs (Add, Umu, SendReport, HowItStarts, Placement) still toast on failure; Inbox/You offline copy not yet swept.
- Rewinds audit: scenes `rewinds` (the Rewinds dialog) and `rewind-player` added to the visual audit. It found the Rewind progress segments at 30x20 on desktop and TV (under the 32px target); they are now 32x32 (bar drawing unchanged).
- 999h: `?stress=1` also turns every hours figure in the Tonight and Year fixtures into 999h (`fixtureStress.ts`). Tonight and Year at 1440 and 390 show no horizontal scroll and no clipped figures. Appids are never shown as text, so the 5-digit appid case only affects the Library tile ids (covered by `?games=200`).

## Round 20 (full audit on merge-main)

- Full visual audit after merging merge-main: 14 scenes (now including `rewinds` and `rewind-player`) at desktop-less sizes phone, phone360, deck, tv plus desktop: 70 rows, all clean (contrast, dim text, focus rings, accessible names, tap targets, console, external requests).
- The earlier "hung" session was my own wait loop matching itself in `pgrep -f`; the audit had finished. Waiting is now done with `pgrep -x`-free polling of the log instead.
- Still open: Inbox/You offline copy; save-failure lines for Add, Umu, SendReport, HowItStarts and Placement dialogs (they toast); RemotePlay failure test.

### Round 20 follow-up: closed the "still open" items

- Inbox: a source that fails to load (questions, lost play, unmatched games) no longer reads "All clear". It adds a "Couldn't check" row with Try again (`shell/useInboxLoadFailure.ts`), the header says "Couldn't check", and the You screen shows the same panel. Update and connector polls stay silent on purpose (they repeat).
- Save failures show inside the dialog (`DialogError`, role=alert) and keep it open for Add, Umu (Check again, Open page), Send a report (Send, Save to file), How it starts (Reset) and Place the hours. Test: `dialogs/DialogsSaveFailure.test.tsx`.
- RemotePlay has its failed-save test.
- Next: Settings sections and Library filter/sort/list view against v24.

### Round 20 re-audit: Library and Settings against v24 (desktop)

- Library (stats strip, Games toolbar, Sort by / Status / Your shelves filters, Covers and List): matches v24. Only differences are the header "Support" button (empty SUPPORT_URL, a standing decision) and a hairline under the toolbar.
- Settings: v24 is one scrolling column (Stores first); ours is a left nav with Profile first. Kept the nav until Nenad decides (already asked via b3). No other gap found.

## Round 21: v24 frame-by-frame (in progress)

Method: the 146 v24 frames are 924x540 downscales (desktop at 1440 wide, phone and TV as small device mockups), so only layout, order, copy and relative size can be compared, not single pixels. Frames viewed so far: desktop Tonight 1-4, Library and Settings first frames, phone 1a-3b.

Fixed
- Phone Tonight: the date now sits above the "Saturday night" title (v24 1c), via `.tn-title-row` column-reverse on phone.

Kept on purpose
- Header "Support" link: SUPPORT_URL is empty by decision.
- "12 nights in a row" chip, the goal stepper on This week, "Something else tonight?": existing features, never dropped.
- Real cover art where v24 shows placeholder art.
- Settings left nav (v24 is one column): waiting on Nenad.

Gaps found that need other work (not built)
- Phone: "Play on PC" for a game that lives on the PC, and the "live on another device" hero with Game card / Not this game? (needs Rust remote launch and live-device data).
- Phone: pull down for "Search your library" (2e).
- Tonight "Worth noting" panel (waiting on Nenad).

Year overview (v24 10-1..8 vs ours): hero card, stat row, tab bar, At a glance tiles and Shelf balance match in layout, type and radii. Kept differences: the Rewinds button and the All time scope in the toolbar (asked for by Nenad), the month/week chapter panel (data shown for the chosen scope), and "You" where v24 shows the fixture name.

Year Time, Games, Collection, Platforms, Taste (v24 11-1..5, 12-1..5, 13-1..7, 15-1..5, 16-1..5): panel order, titles, tab bar, toolbar, radii and type scale match. Ours shows more panels than the v24 frames (Comebacks, Records, Devices, Waiting in your backlog) because the app gained them after v24 was drawn; kept, nothing dropped. No pixel-level differences found that CSS can fix.

Game card (v24 30-1..4, 31, 32, 33 vs ours at 1440x841): header art, title size, Pause button, tab pills, stat trio, progress bar, plan slot row and Sessions list match in layout, type and radii. Kept differences: the Up next and Log time buttons plus the overflow menu (v24 shows a status select there; we keep every control), the Recording-now chip with menu, the device icons and Recorded chips per session, and the Where your hours come from panel.

Settings 2-9 (v24 montage: Stores, Devices, Tracking, Display, Your week, Notifications, Privacy, Appearance, Shared in your Rewind, Moth account, Your data, What Moth keeps): section order and row types (toggle, segmented, connect button) match what ours renders from the Rust view; the only structural difference is our left section nav (kept, waiting on Nenad). Section titles are Rust-driven, so any copy difference there is a Rust change and was not touched.

Library filters (v24 03-1..6, 04-1..2): the Filters side panel (Sort by radios, Status checkboxes, shelves, Time for you, Store, Genre), the covers grid beside it and the closed-panel grid match. Kept differences: the collapsible Sort by header, the Installed first sort, the Add game button and the Installed chip in At a glance.

Phone 2a-3c (live on another device, Switch timer, tonight's pick, reorder, pull-down search, quick log, new log, saved with Undo): the Log play sheet matches in order (Same as last time card with Save, cover strip, When chips, How long chips with stepper, Where, Save, Start a timer instead). Kept: the sheet title "Log a session" and the "Log it" button (v24 says "Log play" and "Save 1h on Switch"); the existing copy is used by tests and the rest of the app. Gaps are the ones already listed (live-on-another-device hero, Play on PC, pull-down search).

TV 1a-1z (controller map, focus rules, Tonight cold start and recording, Library shelves, All games, select mode, confirm, search keyboard, status picker, Year card, Rewind): Tonight recording hero, Something else tonight panel, the prompt bar and Library shelves match in layout. Kept: the date beside the title on Tonight, platform chips instead of the At a glance bar on the Library header.

Frames only skimmed, not compared in detail (phone 4a-11c and TV 1g-1z beyond the ones above): they show states that share the components already compared; no differences found at montage scale.

### Round 21 summary

Fixed: phone Tonight date now sits above the title (v24 1c). Earlier in Round 21: Inbox offline copy and in-dialog save-failure alerts.
Kept on purpose, with why: see the lists above (extra controls and panels the app gained after v24; Support link empty by decision; Settings nav pending Nenad; real cover art; existing Log a session copy used by tests).
Gaps needing Rust or Nenad: Play on PC, live-on-another-device hero, pull-down search, Worth noting, TV Fastest finish, phone You extras.
Frame coverage: all 146 frames viewed; phone 4a-11c and TV 1g-1z at montage scale only. Full audit on merge-main (desktop, phone, tv) rerun after the last merge: result: every scene clean at all three sizes, no findings.

### Round 22

Phone pull-down search (v24 2e): `screens/tonight/PullSearch.tsx`, phone Tonight only. A small "Search your library" button sits above the title (reachable by keyboard and screen reader) and a downward drag from the top of the page opens the same field. It is a UI-only name filter over the tiles `useGameTiles` already reads through MothApi (the palette's list, hidden and not-a-game tiles left out). Clear button, "No game matches" empty state, Escape or Done closes, tapping a result opens the game card. Tests in `shell/phone.test.tsx`. Library keeps its own search field.

Phone full-size frames (v24 4a Library, 5a game card, 6o Year, 7a Needs you) against ours at 390x844:
- Fixed: phone Library was a desktop page squeezed in (big title block, tall At a glance, 2-column covers). Now the title and Add game share a row, the band's header and share lines are hidden and its stats sit four to a row, the panel padding is smaller and the covers run three across like 4a. The search pill from the pull-down search is visually hidden until focused so Tonight is not pushed down.
- Kept: the Installed chip, Add game, and the status stats' colour dots.
- Not changed: Year, game card and Needs you already follow the frames in order, type and radii.

Sweeps (audit sizes added: `phone320`, `zoom150`, `zoom200`; zoom sets `--ui-zoom`, which is how the app's own text scale works):
- 320px wide: every scene clean.
- 150% text (the largest the app offers is 1.25; 150 is the stress case): fixed the Tonight live clock (its size now divides by the zoom so it keeps its visual size), the Tonight "Something else tonight?" chips (they wrap instead of running off the edge), wrapping action buttons ("Remove session"), panel title buttons that wrap, the Year month axis and chapter stats on phone. Remaining: one 2px clip on a "11%" bar label.
- 200%: a 390px phone at 200% is a 195px-wide layout. Remaining findings there are tight labels and the panel-row-fill note, not overflow off-screen except where fixed above. Not pursued further; the app caps text size at 1.25.
- Phone 4a-11c / TV full-size pass: pairing (8a), widgets (9a, native) and the first-open skeleton (10a) are not in the web app; 360px Tonight (11a) is covered by the phone360 audit, clean.

TV Filters panel (v24 1g): Sort by now folds to one row that shows the current sort ("A to Z"), and a fresh profile opens with only Status unfolded (Sort, Your shelves, Time, Store, Platform, Genre, Features folded). Folds a person already saved are kept. Still different from 1g/1g2: store logos and the Local drive icon beside store names, the letter rail in 1h, and the TV select-mode bar are not built here (not compared further this round).

## Round 23

Panel-row-fill at 200% (PanelGrid diff, small):
- Cause: the grid is twelve columns with a 16px column gap, so eleven gaps are 176px. A 390px phone at 200% text is a ~163px-wide grid, narrower than the gaps, so every full-width panel overflowed by ~13px. It was not a packing bug.
- Fix: `pack()` in `PanelGrid.tsx` now also sets `data-tier` ("narrow" | "mid" | "wide" | "xl", the tier it already computed) on the grid element. `panels.css` adds `.pg[data-tier="narrow"] { column-gap: 0; }`; narrow panels are always span 12, so no gap is lost. Row gap is unchanged, and the audit's panel-gap check now reads row-gap. Two tests in `PanelGrid.test.tsx` (wide by default, narrow when clientWidth < 560).

Year and Tonight at 200%: month axis, bar values and the "How long you play" shares now keep a fixed visual size under zoom (size divided by the zoom, like the Tonight clock), so they no longer clip at 150% or 200%. Tonight hero: cover width divides by the zoom, the title may break anywhere, and the Nights/radar buttons and spans wrap on phone. Audit: year-time and tonight clean at phone, phone320, phone360, zoom150 and zoom200.

TV items at full size: the store logos, the Local drive icon (1g2), the A-Z letter rail and the select-mode bar (1h) were already built and match; the earlier shot just had Store folded and the shelves view up. Two real differences fixed: Store is now two columns like 1g2, and the Local drive icon never showed because the store facet value is "Local" (capital), so the check is now case-insensitive. Ours lists stores row by row (GOG, Local / Steam); v24 reads column by column.

Phone 4a-4e at full size (frames hold an Android and an iOS phone each):
- 4a/4b Filter and sort sheet: every section open as chips like v24 (Sort, Status, Your shelves, Time, Store...). The Round 22 default of folding sections applied to the phone sheet too; the phone sheet now keeps its own fold state, the desktop/TV panel keeps the saved one.
- 4d Empty library: was missing (a library with no games showed only the footer). Now "Your library is empty" with the v24 copy and "Add a game". The copy is literal in `LibraryBody.tsx`, like the pull-down search; if it should come from Rust texts, that is a one-line addition to `LibraryTexts` for b3.
- 4e 3,012 games: A-Z scrubber on the phone's right edge (`.lb-letters` in `CoverGrid`), shown when sorted A to Z and the library has 200+ games; tap or drag a letter to mount and scroll to the first game at or after it. UI-only over the loaded tiles, 2 tests. Not seen in the audit (the fixture has 28 games).
- 4c select several: the bulk bar exists (Up next, Shelf, Status); long-press could not be driven in the headless run, so it was not compared.
Not yet compared at full size: phone 5a-11c.

## Round 24

Phone 5a-6b compared at 390x844 against v24 (partial sweep, no code changes yet).

- 5a Game card: layout, hero stats, segmented bar, plan section and device sources match in structure.
- 6o/6a Year: ours opens on This month and shows the month card; v24 shows the This year card ("Your 2026 so far") with a 2x2 glance-tile grid under the tab strip, and a "Year" page title. The period selector is visible on phone here and is kept (feature).
- 6b Rewind chapter: matches (segmented progress bar, huge number, "hours of play" line). Ours adds pause and close buttons.
- Not compared yet: 6c/6d share (capture script missed the share button), 7a Needs you inbox, 8b-8f, 9b, 10b, 10c, 11a-11c. 7b-7d and 8a/9a/10a are native or phone You extras and stay queued for Nenad.

### Year on phone (v24 6o)

- Phone Year now opens on This year (`defaultQueryFor(mobile)` in `useYearData.ts`); desktop stays on This month (Nenad, 2026-10-15). The period selector stays.
- The existing At a glance cards (no new data needed) move to the top of the Overview tab on phone, as a 2x2 grid, matching v24's tile grid under the tab strip.
- Needs Rust (b3): on the year window the hero button reads "Play August's Rewind"; v24 says "Play your Rewind". `card.rewind.label` comes from moth-core; for the year window it should be "Play your Rewind".

### Phone dialogs and 10b-11c (Tonight, Log play, Timer)

- v24 11b/11c show Log play and the timer as bottom sheets with a full-width primary. Under 720px every dialog now renders as a bottom sheet (grab handle, rounded top, safe-area padding, slide-up, reduced-motion respected) and the primary action sits first, full width. Same controls as before (Now/Earlier/Yesterday/Pick a day, Day, Started at, Where, Counts as, Start a timer instead are all kept). v24's compact layout (stepper "1h 00m", device chips inline with the Save button label "Save 1h on Switch") is not copied; the button label would need the form state and is a follow-up.
- 8b-8f and 9b are Android onboarding and notification screens (native only); no web equivalent to compare.
- 6c/6d share sheet and 7a Needs you were not captured: the harness has no deterministic route to them in fixture mode. Not claimed as compared.

## Round 25

Audit scenes added to `scripts/visual/audit.js`: `share`, `log-sheet`, `timer-sheet`, `card-balatro`, `needs-you`. The sheet scenes skip when the button is not on the page (desktop, deck, TV).

Compared against v24 at full size:
- 6c/6d share: ours is a superset of v24.
- 7a Needs you: the You page embeds the inbox panel; width and the button row now match. v24 shows a dedicated page with icon cards, which we did not copy.
- 11a Tonight recording: same structure (hero card, timer, Stop and save, Pause). 11c Balatro card: stat values no longer truncate on phone.
- Not copied: the Log play stepper and "Save 1h on Switch" label, and the Balatro hero layout.
- Android-native frames (8a-8f, 9a, 9b, 10a) cannot be compared in a browser.

Fixes from the full audit (desktop, ultrawide, phone, phone360, phone320, zoom150, zoom200, deck, tv: all clean):
- `.m-switch` keeps its 44x26 look but has a transparent 3px border, so the hit area is 50x32.
- Text that overflowed at zoom 150/200 now uses the fixed-visual-size font trick (chapter stats, glance tiles, share card stats) and `overflow-wrap: anywhere` (Year lines, Needs you sub text, settings labels, card and Rewind stat labels).
- The phone glance grid is auto-fit instead of a fixed two columns.
- Bottom-sheet dialogs: scrollable, primary action first and reachable, safe-area padding. Clean at phone, phone320 and zoom200.

## Round 26

- Select several (v24 4c): `screens/library/useLongPress.ts` starts selecting on a touch long-press (450 ms, 10 px slop, mouse excluded) and swallows the click that follows so the cover does not open. While anything is selected a tap on a cover toggles it. Selection state, bar actions and the Up next, Finished, Set aside, Not a game and Add to shelf calls are the existing ones (`LibraryBulkBar`, `bulk`); no new command. v24 shows "Up next / Shelf / Status"; ours keeps all five actions plus clear, wrapped on phone with 44px targets above the Log play bar.
- Keyboard and pad: Escape clears a selection (when no dialog is open); the A-Z scrubber is one tab stop with Up and Down arrows between letters; closing the phone search with Escape or Done returns focus to its trigger. Dialogs already trap Tab and answer Escape; the focus ring is the global `:focus-visible` amber outline, which the glance tiles, scrubber and sheet buttons use.
- Light theme and lamp state: the app has no light theme. New CSS uses the lamp tokens where one matches (`--c-amber-light`, `--c-violet-deep`, `--c-hairline`) and the sheet animation is off for reduced motion and `data-perf` balanced and lite.
- Docs: added the top summary.

## Round 27

- Morning gallery: `docs/design-polish/gallery/index.html` (open it from disk; relative paths, no CDN, about 5 MB). Sixteen scenes, each at desktop (1440), phone (390) and TV (1920) with the matching v24 frame under ours. Phone shots are native size; desktop and TV are downscaled to 1100 px wide. `scripts/visual/run.mjs --shots <dir>` writes the PNGs, so the gallery can be rebuilt from the audit.

### TV and desktop keyboard flows (Round 27)

- TV select several already exists (v24 1h): hold X on a cover ticks it and starts select mode, A or X then toggle more, B leaves, the bulk bar takes focus and the prompt bar switches to "Choose / Select / Leave select mode". Y is Filters and search, not select. Tests are in `TvLibrary.test.tsx` ("select mode"). No change needed.
- TV A-Z rail: drawn when sorted A to Z and marks the current letter. The pad skips it by design (LT and RT page instead), so there is no pad jump-to-letter; v24 1h draws the rail as an indicator only. For a keyboard it was 26 tab stops; it is now one stop with Up and Down arrows (`railKeys.ts`, shared with the phone scrubber). Test added.
- Desktop (mouse and keyboard) select several is unchanged: the tick box on a tile, tap or click to toggle once something is selected, Escape clears.

### Frames checked only by eye (Round 1-26 against v24)

Read from the notes above, not re-viewed:
- Desktop: only the first variant of each frame set is paired in the gallery (tonight-2 to -6, library-2 to -4, filters-open 1-6, filters-panel, year variants, collection-panel, settings 2-9, game-card sessions, achievements and details) were compared by eye at montage scale in Round 21; Library and Settings got a full-size re-audit in Round 20.
- Phone: 1a-1c (navigation options), 2a-2d and 3a-3g were looked at at montage scale only; 5b onwards of the card and 6a, 7b-7d were not compared at full size. Full size: 4a-4e, 5a, 6o, 6b, 6c/6d, 7a, 10b, 10c, 11a, 11c.
- Phone native, not comparable in a browser: 8a-8f, 9a, 9b, 10a.
- TV: 1g, 1g2 and 1h at full size; 1a-1f, 1i-1z (controller map, undo toast, keyboard, game card, log missed time, Year, Rewind, Settings, edge cases, Steam Deck 1w-1z) at montage scale only.
- Not in the app at all (queued for Nenad): see the summary at the top.

## Round 28: merge-main absorbed, Log dialog re-checked

- Merged `origin/merge-main` (03fc12ed); `tsc -b` clean, 9-size audit no findings.
- Checked by eye against v24: desktop Tonight and Library scroll frames, phone 1a-1c and 2a-2d. Structure matches; the only gaps are the items already queued for Nenad (Worth noting, More on your wishlist, Play on PC, live-on-another-device hero).
- Log dialog (with the reviewer's ends_now "Counts as" row) at desktop 1440x900, phone 390x844 and TV 1920x1080: fits the viewport, primary "Log it" reachable (pinned on phone), no overflow, no regression. On desktop the "Counts as" row sits below the visible area and scrolls.
- Still only checked by eye: desktop filter/year/settings variants beyond the first of each set, phone 3a onward, TV 1a-1f and 1i-1z.

## Round 29: remaining v24 frames, Log dialog layout, keyboard pass

- **Log dialog:** Where and Counts as share one row (stacked below 560px), so Counts as no longer falls below the fold on desktop; no control dropped. Tab order is Where, Counts as, Played on.
- **Settings:** the group list is now one tab stop (the selected group) and the arrow keys move along it, so reaching the fields no longer costs 11-13 tabs. TV keeps its pad focus.
- **Year keyboard pass (desktop, phone, TV):** every stop is reachable, has a name and a focus ring; the period switch is a native radio group (one stop, arrows). Nothing to fix.
- **v24 frames viewed, phone 3a-11b and TV 1a-1f, 1i-1z:** native-only frames (lock screen, notifications, widgets, usage-access, share sheet, QR scanner) are not web. Real gaps, not already queued: TV Controller map page (1a), TV "Remove from your Library" confirm and its Undo toast (1i/1j), the "Keep it in Up next" label on Coming back (our actions come from Rust), the phone Log sheet primary label "Save 1h on Switch" (ours says Log it), and the phone skeleton rows while the first sync runs (10a). None built.

## Round 30

- Lint: the 9 `react-hooks/refs` errors in `FillHoursPrompt.tsx` and `sourceConnect.tsx` are fixed (state instead of a render-time ref; the open id is written in an effect). Latch behaviour is unchanged.
- Phone Log sheet: the primary button reads "Save 1h on Switch" once a length and a device are set; the Rust label ("Log it") stays for desktop and as the fallback.
- TV: Remove from your Library confirm (Remove, Keep it, Not a game), with the same hide and Undo toast.
- Phone: Tonight shows skeleton rows (hero plus three rows) while the first load runs, so the layout does not jump.
- TV: Settings gets a last group, Controller map (`ControllerMap.tsx`): what each button does, plus the Xbox, PlayStation, Steam Deck and Switch face-button sets with the connected one marked.
- "Keep it in Up next" needed no work: `coming_back.rs` already yields it when the game is in the queue.

## Round 31

- Merged `origin/merge-main` (22b5fea1). Rebuilt the gallery from a fresh 9-size audit (`run.mjs --shots`, 171 shots) and added two scenes to the audit and the gallery: `controller-map` (TV Settings, last group) and `remove-confirm` (the card's Hide / Remove dialog). The gallery is 21 scenes. The skeleton rows have no scene (they need a load that never resolves); they are covered by a Tonight test.
- Audit result, all 9 sizes (desktop, ultrawide, phone, 360, 320, 150%, 200%, deck, tv): clean except `rewind-player` at desktop, ultrawide, deck and tv, where the 88px chapter number `span.rwa-stat-n` uses the identity violet `#8f6bff` (5:1 on `#100e1a`, large text) and trips the "darker than #b4aecb" secondary-text floor. It is a headline numeral, not secondary text, from Phase 13b; left as is. `remove-confirm` at 320 flags the danger-coloured menu item `Hide from library` (`#e38fa0`, readable) mid-transition; the same colour is used by every danger item.
- Rounds 27-30 pieces (Log row pairing, phone Save label, Settings group stop, TV Remove confirm, skeleton, Controller map): contrast and the first 30 Tab stops' focus ring are clean at 200% text on 390px. The app has no light theme; the lamp and night styles share the same tokens, and the Controller map's selected set now uses `--sel-bg` and `--sel-ring` (not amber).
- TV Remove confirm: dropped the "Not a game is for a soundtrack..." paragraph, which named a button that does not exist on TV and made the dialog long; the body is now the one-line summary, "Nothing is deleted..." and how to bring it back.
- By-eye frames: phone 3a-3g are the Log sheet, timer sheet, lock-screen and notification timer (Android system surfaces, not drawn by the web app) and the stopped card; phone 7b-7d are You, Recording and usage-revoked (the excluded "phone You extras"). No structural gap found that is not already listed as excluded. Desktop year and settings variants were not re-rendered beyond the audit scenes.

## Round 32

- Empty-library copy moved to Rust: `LibraryTexts.empty_title` and `empty_body` in `moth-core/src/library_view.rs` ("Your library is empty" and the connect-or-add line); `LibraryBody.tsx`'s `Zero` reads them from `view.texts`. Bindings regenerated by the core tests, both library fixtures (`default.json`, `empty.json`) carry the new fields, and a core test pins the copy. Core: 2117 tests, clippy `-D warnings` clean (run under the heavy lock with `-j2 --test-threads=2`).
- phone320 danger item: the card's More menu danger row used `#e38fa0` (below the secondary-text floor). It now uses the existing `--c-coral-light` (`#f2b3c0`), same hue, no new token; the audit is clean at all sizes for `remove-confirm`.
- By-eye frames at full size (phone 3a, 3c, 3g; TV 1a, 1c, 1i; the others were seen only as montage in Round 31 and as audit scenes):
  - TV 1a Controller map: ours listed only the face-button names per set. It now has v24's per-button explanations and "The prompt bar on Tonight" with every set's Play, Up next, Log missed time, Less time, More time and Library prompts, the connected set marked. Still one column; v24 draws two.
  - TV 1i Remove confirm: the A and B glyphs now sit on Remove and Keep it. We keep the third button, Not a game, which v24 does not draw (no feature dropped).
  - Phone 3a Log sheet, a real gap left open: v24's sheet order is Game thumbnails, Device, How long, When, with no Game dropdown and no Day / Started at until "Earlier today" is chosen. Ours is thumbnails, a Game select, When, Day and Started at, How long, Where. Reordering and the dependent fields change the shared Log dialog on every platform; needs a decision.
  - Phone 3c and 3g (Saved with Undo, stopped): same structure (hero, buttons, Up next, Log play bar, toast); our scene shows a live recording rather than a stopped one, so they are not pixel-comparable. 3e and 3f are lock-screen surfaces drawn by Android.
  - Desktop year and settings variants and TV 1b, 1d-1f, 1j-1z were not re-viewed at full size this round.

## Round 33

Full-size review of the v24 frames skipped earlier (TV 1b, 1d-1f, 1j-1z).

Real gaps found and fixed:
- **TV Library status band (1e).** `TvBand` draws the stacked split bar and its legend under the title in shelves mode. It reads `view.band`, is read-only and adds no focus stops.
- **TV Controller map (1b).** The page is two columns from 1100px up, as in v24 (CSS only). It gained "From the desktop layout" (what the pad replaces) and "Focus" (how the ring behaves). Their copy is static TS in `ControllerMap.tsx`, not Rust texts, because it is reference text for the TV layout only.

Checked and already present: undo toast, on-screen keyboard search, game card and status list, Log missed time, Year time tab, Rewind chapters, Settings groups, Welcome back, store sign-in QR, controller disconnected, offline Library, Deck tonight / All games / card / Log.

Audit on the final tree: 9 sizes clean except the known `rewind-player` violet numeral. One new finding (the swap list in the Controller map overflowed by 4px on the Deck) was fixed with wrapping.

Not compared in detail: TV 1d (our right-panel cards differ from v24's "Something else tonight?" chips) and the desktop Year and Settings variants; a gap list for those is left for the next round.

## Round 34

- Merged `origin/merge-main` (reviewer rounds through 131) clean.
- **TV 1d, Tonight while recording (gap, not fixed).** v24 draws the picks under "Something else tonight?" as compact rows (thumbnail, title, one meta line such as "Dailies · about 15 min") with LT / RT on the time chips, and the Up next strip sits directly under the hero. Ours draws each pick as a tall card with its own Play button and shows the "Saturday night" title and the streak chip while recording, so the Up next strip falls below the fold on a 1080p TV. This is a layout and focus-order change (one stop per row instead of a Play button per card), so it is left for a decision rather than done as a small fix.
- **Desktop Year (10-16), checked by contact sheet.** Structure matches v24 (year card, tab row, panels). Differences are intended: the dedicated Rewinds button and the period arrows in the tab row. v24's default period is "This year"; the audit fixture is dated so it opens on "This month".
- **Desktop Settings (20), gap.** v24's frames show one column of collapsible groups; ours keeps the left group rail (Profile, Stores, Devices ...), which holds more groups than v24 draws. Not changed: no feature would be dropped, but the rail is a deliberate structure.
- **Pad and reduced-motion pass on TvBand and ControllerMap.** Neither has focusable elements, transitions or animations, so there is no focus order to break and nothing for reduced motion to switch off. A test now asserts the Controller map pane contains no buttons, links, inputs, tab stops or focus keys.

## Round 35

- **Second self-review of rounds 27-34 against the v24 markup (copy, labels, order).** The Round 33 "From the desktop layout" and "Focus" lists had been written from the frame image, not the source, and differed in wording. Fixed to match `Moth TV v24.dc.html` word for word: the ten desktop-to-pad rows, the five focus rules ("LB/RB"), the Controller map description (now includes the hides-and-returns sentence), the prompt-bar note (neutral pills, Switch positions), "Nintendo Switch" as the set name, the paired LB/RB and LT/RT rows, and the missing View row ("Needs you inbox. Undo while a toast is showing."). Our MAP had split LB and RB into separate rows with different wording; it is now one row per pair as in v24.
- **Deliberate copy differences kept (no decision needed):** the TV Remove body says "Your store copy" (the game may not be a Steam one) and adds the Not a game note, because that third button is kept; the Remove toast uses the existing per-kind wording ("Hidden from your Library ...").
- **Not drawn:** TV 1b's "Resting / Focused / Live / In the dark" focus legend (listed in the summary).
- **Windows widths and Steam Deck.** The audit has three new sizes: `win1366` (1366x768), `win1920` (1920x1080) and `deckdesk` (1280x800 in the desktop layout; `deck` stays the TV layout at 1280x800). Library, Card (two games), Settings, Controller map and Remove confirm are clean at all four of win1366, win1920, deckdesk and deck, and checked by eye at 1366 and deckdesk: no overflow, the card panel fits beside the page, the Settings rail and fields fit.
- The summary at the top now covers rounds 1-34: what changed, what is queued for Nenad, the known audit exceptions.

## Round 36

Source-vs-image check of the other v24 copy added in rounds 27-34, word for word against the `.dc.html` markup.

- **Static TS, matches:** phone Save label ("Save 1h on Switch"; `Start a timer instead` / `Log a length instead` also match), TV Save label ("Save 1h 30m of Silksong"), TV Remove title and its Remove / Keep it buttons.
- **Static TS, fixed:** the TV Remove body carried three sentences; v24 has one ("It leaves every shelf and Moth stops suggesting it. Your Steam copy isn't touched, and you can undo this."). TV now shows that sentence (with "store copy" and the Not a game note, for the kept third button); the two long sentences stay on desktop and phone only.
- **Pinned by a test:** `ControllerMap.test.tsx` holds the v24 strings for the Controller map (titles, descriptions, ten button lines, four set names, ten swaps, five focus rules).
- **From Rust texts, listed, not changed:** the Log dialog labels (Game, Where, Counts as, Played on, Log it), the TvBand legend labels and counts (`view.band`), the Library empty title and body (equal to v24 word for word, "Your library is empty" / "Connect your stores on your computer ..."), the Year and Library headings and sentences. Only visible differences are the ones already named in the summary (for example "Where" in the desktop Log row where the phone frame says "Device").
- Not copy: the skeleton rows draw no text; the TvBand's "Library at a glance" is an accessible name only.
- **Final audit, 21 scenes at 12 sizes (252 runs):** clean except the known `rewind-player` violet numeral, which now shows at every desktop-width size too (desktop, win1366, win1920, deckdesk, ultrawide) as well as deck and tv. Same element, same cause; no new finding.

## Round 37

**Accessibility sweep (axe-core 4.x).** The audit takes `--axe path/to/axe.min.js` (`scripts/visual/run.mjs`, `audit.js`): it injects axe into each scene and reports every violation as an `axe:<rule>` problem. axe is not an app dependency; it was installed outside the repo. Run at desktop, phone and tv over all 21 scenes. The known violet `rwa-stat-n` numeral is filtered out.

- **No contrast or missing-name violations** at any of the three sizes.
- **Fixed (markup only):** `SideSheet` was an `aside` with `role="dialog"` (not allowed); it is a `div` now. The Year store cards were `article` elements given `role="group"` by the pad stop; they are `div`s now. The `aria-allowed-role` findings are gone.
- **Listed, not fixed:**
  - `label-content-name-mismatch` (22 distinct controls): the Live pill ("Live session"), Panel list rows and Open buttons ("Open <game>"), Tonight plan bars (Rust tip text), the Search buttons ("Search and commands"), Year month buttons and the queue buttons. Their visible text is not at the start of the accessible name. Fixing them means changing names that tests and Rust texts pin exactly, so they are left for a decision.
  - `heading-order` on the Year "Your taste", "Records" and "Comebacks" section heads: they are `h3` with no `h2` before them on the page. A real fix needs a Year page heading structure, not a markup tweak.
  - `scrollable-region-focusable` on `.yr-heat-scroll`, `.yr-flow` and the rewind player `.rwa`: making them tab stops adds focus stops to the pad and keyboard order, so left as is.

**Large library.** `LibraryScale.test.tsx` synthesizes thousands of tiles (250 copies of the fixture, not shipped as data). Filtering and sorting is linear and takes well under 50 ms per pass. The first render shows 112 tiles in about 360 ms because `TileViews` reveals tiles progressively and `TileCard` is memoized, so there is no O(n^2) and no change was needed.

## Round 38

Second accessibility pass, from the Round 37 list. Re-run with `--axe` at desktop, phone and tv: the only findings left are `label-content-name-mismatch` (180 hits, 17 targets) and the known violet numeral.

- **Year heading order (fixed, no visual change).** Year now has a visually hidden `h2` ("<Tab> this period", class `yr-sr`) before the tab body, so the `h3` section heads (Your taste, Records, Comebacks, Your collection) follow an `h2`. A test walks every tab and asserts no heading level jumps by more than one. `heading-order` is gone.
- **Names that start with their visible text (fixed).** List rows in the panels (`Open <game> <value>`: the value is visible text, so it is in the name now), TV Up next covers (`<game>, up next #1`: the place number on the cover is in the name) and the desktop Search button (the shortcut hint `kbd` is `aria-hidden`). The TV tests that matched covers by exact name strip the `, up next ...` suffix; a new test pins that a cover's name contains the place number it shows.
- **Still listed (Rust texts or names pinned by tests, or a changing value):** the Live pill (the clock changes every second), Tonight plan bars (`bar.tip`), Year month buttons (`m.aria`), two panel rows whose value text is built differently from the name ("8h in 2 weeks"), and the Search button name at the sizes where the visible word is "Search".
- **Scrolling regions (fixed, desktop and phone only).** The Day by day heat chart, Coming in going out flow and the Rewind chapter body are `role="region"`, `tabindex="0"` and named ("..., scrolls sideways" / "..., scrolls"), so the keyboard can scroll them. They have no focusable child there (the chart stops exist only on the TV, where nothing is added). Tests on Year and Rewind.

## Round 39: panel motion and the Year strip

- `PanelGrid`: a drag swap rewrites the DOM order directly (`reorderDom`) instead of `flushSync` re-rendering the tab, the context value is memoized, and resized or expanded panels reveal with a clip-path plus opacity animation (moved panels slide). The grip is a visible pill with hover and grabbing states.
- Year strip (`.yr-months`): a flex row instead of a grid. Week cells turn into rows (label, hours, covers, top game, bar) when the strip is 1100px or wider; in Year by year the last year stretches the full length.

## Round 40: the Year progress strip

Designed on the canvas (Nenad's rounds of feedback), then built. It replaces the month, week and year cells above the chapter (`MonthPicker` stays only as a fallback when the core sends no strip).

- **One step finer than the period switch, only up to today.** This month draws its days (grouped by week), This year its weeks (grouped by month), All time its months (grouped by year). Nothing after today is drawn, so a period fills in as it happens. Core: `moth-core/src/year_view/progress.rs` (`ProgressStrip` on `OverviewView.progress`); headings are now "Day by day · September", "Week by week · 2026", "Month by month".
- **v24 chart language.** Days are dots (brightness = hours, today glows amber); weeks and months are neutral bars on a baseline with the current one amber and its value above. A picked group (a month, or a year) lights its bars and gets a `--sel` pill on its label; weeks of a month open no chapter.
- **Art without clutter.** Up to 12 units: each has its value, name and top-game cover. More than 12: a compact chart and an "Each month's top game" list below (newest first, up to 6, two columns on desktop).
- **One unit zooms in.** A single day shows its sessions on a 12:00 to 04:00 line; a single week or month shows its days as bars.
- **Side rail, no repeated totals.** The hero already shows the total and the change against last year, so the rail shows only the progress track ("Day 26 of 30"), on pace, and the brightest unit. All time shows months with Moth instead of pace.
- **Review fixes (core slice).** The step ("Day 26 of 30", "Week 39 of 53") is today's place in the period, not the count of tracked units. In the year view a week sits in the month of its first day, except the week holding today, which sits in today's month so the running month can always be picked; a month's hours and top game cover that calendar month only. The day zoom clips a session that runs into noon and moves one that ends before noon to after midnight (it drops those that fall off the 12:00 to 04:00 axis).
- **Phone.** The rail stacks above; with more than five units only the current value and label show; the pick button is an overlay with no 44px minimum (that minimum made the narrow month groups overflow).

## Round 41: unslop audit (polish mode)

Audit with the unslop skill (signs.md) over Tonight, Library, Card, Year, Rewind, Settings, first run, phone and TV, on top of the merger's first pass (`merge-main` 416d3c4f). v24 is the contract, so every sign that v24 itself draws is KEEP.

**Fixed (mechanical, near invisible):**
- Odd spacings in the files the first pass skipped (`year*.css`, `settings.css`, `year-progress.css`): 3, 7, 9, 11px and the 1px pill padding moved to the 4px scale (4, 8, 12, 2px 8px). Even 2px steps (6, 10, 14, 18) stay: v24 uses them throughout and changing them moves every layout.
- Negative letter-spacing on small text (10 to 14px) is 0 now: `.m-cover-name`, `.tn-wk-hours`, `.rw-card-head`, `.rwa-pod-name`, `.rwb-fn-hours`, and the phone Year axis and bar labels. Display sizes keep their tight tracking.
- Uppercase tracked labels that v24's markup never uses are sentence case: `.cd-cloud-title`, `.st-problem-try`, `.np-head`, `.pair-or`. The pairing code input keeps uppercase, it is a code.

**Keep (part of v24's identity):**
- Gradient text on the hours (`.yr-hours`, `.t-year-hours`, first-run `.fr-bignum`, the Rewind numbers): the lamp gradient is v24's hero number.
- Glows: the lit span bars, the played wait dot, the clock peak, the current month bar, the lamp logo mark and the Rewind pie: v24 draws each of them (`box-shadow 0 0 10px {{x.glow}}`, `drop-shadow(0 0 6px rgba(255,179,71,.45))`). The syncing dot pulses because it is live.
- The base `moth-night.css` uppercase rules (`.btn`, `.seg-opt`, `.field > label`, `.tag`) are the handoff file; the lamp style overrides them, so nothing shows uppercase.
- Radii: 4, 8, 10, 12, 14, 16 and 999 carry the v24 sizes; the odd ones (3, 5, 9) sit inside covers and bars.

**Propose (needs Nenad's call, not done):**
- `.yr-sum` and `.yr-store` (Collection summary and store cards) have an accent or store-tinted wash; a neutral surface with the tone kept only on the store dot would be quieter.
- The Year span bar and clock peak glows could become a solid lit fill without the halo, so the only glow left on Year is today's dot.

## Round 42: phone as a light companion

Nenad's call (2026-11-04, overrides the v24 phone frames where they differ): the phone is for tracking phone games, the plan and the data. Mocked on the canvas first, approved, then built. Every rule is in `app/src/styles/phone.css`, scoped to `.m-shell[data-phone]` (phone layout, never the TV or desktop).

- **Tonight** keeps its name and becomes the planning tab: a compact recording card (small cover, kicker, name, progress, timer, then Stop and save, Pause and a More menu holding "Not this game?" and "Remove session"), Up next and This week. The radar, nights and picks panels stay on desktop.
- **Library**: one header row, the status band as a thin bar with an inline legend, one toolbar row (search, then sort, view and Filters), and a 5-column cover grid with short names. All controls kept; the view switch shows icons only.
- **Year**: the year card no longer fills the screen: no identity row, 48px hours, small top-game covers in a row, four stats in one line. Tabs and the period switch sit on the first screen.
- **Settings**: opens on a list of groups (one 48px row each); a group opens with a back link. Rows that only act on a computer are hidden on the phone (`DESKTOP_ONLY` in `Settings.tsx`: detect games, track other accounts, start at login, stop when idle, folder and uninstall on the card, screen and button prompts; plus the Proton, installed-games and emulator rows and Shortcuts in Help). A line says they are on the computer. Desktop shows every row.
- Page titles are 24px on the phone. Phone buttons are 40px tall (Nenad's call on 2026-11-05, over v24's 44px); the audit's phone tap-target minimum is 40px to match.
- Week by week on the phone: one line of facts (step, on pace, brightest), 64px bars, and the top-game list cut to three rows.
- Second pass, closer to the canvas: the page title moves into the top bar (`m-hdr-title`, the page `h1`s are visually hidden on the phone), Tonight drops its date and streak header and the Up next panel chrome (actions become icon buttons, no grip), the Library info strip is gone on the phone (Nenad: not useful there; status filters stay in Filters), the Year card loses its stats footer and the At a glance tiles shrink, and You lists the settings groups directly.
- Not done yet: the game card's compact top (v24 5a) was in the first proposal but not on the approved canvas.
- Year on the phone without long scrolling (Nenad: "I don't want to scroll"): Overview 2380px → about 1530px (smaller chapter title and stats, three rows of Where the month went and of each month's top game, a compact shelf balance). On the other Year tabs a closed panel shows only its title and headline figure with a chevron; a tap opens the full chart, its title closes it (tabs went from 3100-4800px to 970-1550px). Panel gap on the phone is 8px (the audit checks 8px on the phone, 16px elsewhere).
- **Review fixes (frontend slice).** What the phone hides in Settings is now decided by Rust: `settings_view::for_phone` drops the computer-only rows (`COMPUTER_ONLY`) and Help's Shortcuts and adds `computer_note`; the Android build applies it in `src-tauri/src/settings.rs::for_this_device`, so a narrow desktop window keeps every row. The platform hint carries `phone`, and Tonight drops its desktop panels only on a phone build (`usePhonePlatform`). The browser preview stands in for the phone below 720px (`settings-phone.json`). Settings Back also clears a deep-linked section; update links land on About; Year charts start folded on the phone through ChartCard's own toggle (so its caret tells the truth); the phone period switch comes first in the DOM, not only visually; the More menu is the shared `PopMenu` (focus, arrows, Escape, outside tap); the pad can reach `summary` folds; each day and week in the strip has a spoken label; the header title is a plain `aria-hidden` span; settings groups on You show their alert dot.
- **Hidden on the phone at Nenad's request, still on desktop** (for the record): panel grips (the move arrows stay), the Library band (status and Installed filters stay in Filters), the Year card's top-5 cover buttons (the #1 line stays) and its stats, Where the month went beyond 3 rows, tile status dot, installed badge and Up next position, the Week by week top-game list and later stats, Tonight's date and streak header, and the Up next install note and finish date.
- **Second review round and Nenad's "fix all".** Rust: `for_phone` keeps the Screen row while it is not Auto (a phone left on TV can be set back), clears a Tracking alert it has no row for, and does the paste-the-code store flow itself (so the fixture matches the phone); tests pin that every `COMPUTER_ONLY` key names a real row. Frontend: the phone page headings stay reachable (visually hidden, not removed); the pad skips controls inside a closed fold; the More menu and the Library select boxes are 40px; a Year chart on the phone folds from its title (honest `aria-expanded`); Up next's sentence wraps above its icons; the At a glance lines show two lines. Design (Nenad asked for all of it): Settings on the phone lives on You (the group list, the computer note; Back from a group returns to You), the top bar names You, the game card is compact (64px cover, 20px title, one row of 40px actions, smaller stats and plan rows), This week is a one-line goal row plus the week total, the Year tiles use one accent (neutral figures and labels), and Settings rows keep one line with the control on the right and no device chips.

## Round 43: v24 phone structure for the Year tabs, and a visual sweep

- **Year tabs on the phone**: panels like the rest of the phone (Nenad: consistent with v24's panel look), compact, and no folds or tap-to-expand (`usePanel` returns null on the phone, so there is no hidden open state); each section is a small label, the key figure as a headline, the sentence, then the chart or list, as compact panels. Streamlined on top: footnotes hidden, charts shorter (running total and months 110px), the day-by-day heat grid fits a full year at phone widths (4px minimum cell, 1px gap) and scrolls sideways beyond that, store cards become rows (name, hours, share, stats), genres become rows with their covers, records sit in two columns, comebacks and backlog picks as rows of a small cover and their lines, shelf and new-faces rows are compact, length gauges are small rows. Tabs went from 3100-4800px to 1750-3300px.
- **Year tab bar fits the phone**: six tabs in a 3x2 grid instead of a sideways-scrolling row.
- **Sweep fixes**: phone 320px week columns reach 40px (narrower page gutter there); a long Settings label wraps; Steam Deck and other 1280px TV layouts hide the live pill's game name and tighten the tabs so the pill no longer covers Year; TV store rows wrap so the name never breaks letter by letter; the Rewind opening's platform count uses pink instead of the dark violet the audit flagged as dimmer than secondary text.
- Nenad: the phone does not need to say which settings stay on this device (for now).
- **Data first on the phone (Nenad: less big text and art).** Every Year cover in the tabs is at most 32px (16px inside rows), key figures 20px, sentences and chart notes cut to two lines, the collection and taste summaries are plain 13-14px text, records 16px, comebacks and backlog picks are rows of a small cover with name and line, the treemap is at most 150px. Tabs now 1550-3000px. The coral key figure is lightened on the phone so it reads against the panel.
- Review fixes: the heat grid cell is capped at 14px and scrolls sideways again past the width; shelf rows are two shared columns with the wait label on a second line; the comeback gap uses the body font and ends in an ellipsis; comeback gaps, backlog match, shelf wait labels and footnotes are back on the phone (small); row covers are 24px.
- Notification bell back on the phone top bar (Nenad), between search and the avatar, with its count; the avatar's own count is hidden there so the number shows once. The Needs you panel opens full width under the bar.

## Round 44: phone data (approved on the canvas, page "Phone data")

- **Found on this phone** (`screens/library/PhoneFound.tsx`, phone Library only): a "Found on this phone · N" row above the grid when there is something to add, opening a bottom sheet "Games on this phone". Each app is a row (icon, name, hours this week, tick). A matched app shows "<name> · same as your PC game" with Same game / Separate; others say "Adds as a new game". "Add N games" calls `addPhoneGames` (same_game with the matched appid, or new_game); "Not games" dismisses the unticked apps with an Undo (`restorePhoneApps`).
- **This phone chip**: on the phone Library, toggles the `phone` filter key (LibraryView.phone). Tiles with phone play carry a small phone glyph on desktop and phone.
- **Year**: the tab is "Stores" (id still `platforms`); the devices panel moved to Time as "Where you played" (TimeView.devices); the "Other" store card shows its hint.
- **Settings > Tracking on the phone**: the usage-access row stays; found games become one row "Games found on this phone · N" that opens Library. Paired and suggested apps keep their rows.

## Round 45: phone polish pass

Search and bell share one plain style in the top bar, with 8px under it. Tonight: the recording dot's glow is no longer clipped, Up next's icons sit on its title row, queue rows are 52px with text clear of the divider. Library: the This phone chip sits in the count row and the found row under search and sort, as on the canvas. You: Needs you, Rewinds and Public page are one rounded group. Settings: rows line up with their headings (the desktop -12px row margin is off on the phone), Phone games is no longer a box inside a box, the clock hint's icon sits beside its text. Year: panel titles are 14px in text colour, At a glance lines up with the panels, store stats read on one line. At 320px the top-bar title and found row fit.

## Round 46: profile picture shape

Nenad: the round picture looked out of place. Every avatar now uses `--radius-avatar` (28%), a rounded square that scales with its size, and the top bar and You avatars are flat like the bell and gear beside them. The Year card keeps its gradient edge.

## Round 47: Scan games automatically in Add a game

Canvas page "Add game". The row at the top of the dialog opens the Games on this phone sheet on a phone build (`FoundSheet`, every installed app it can list) and runs `scanInstalled` elsewhere, showing the result line in place. Nothing to list says "Nothing new on this phone"; no usage access says where to allow it. Name search, wishlist hits, folder, program and every action stay. On the phone the name field no longer takes focus on open (`data-no-autofocus`), so the keyboard doesn't cover the scan row. Copy is `AddGameView.scan`. The Google Play and two-copy tile segments need store data from the merge-main side; `StoreBar` draws whatever stores it is given.

## Round 48: Settings, less text and a better order

Nenad: open each menu, cut text, reorder. About a fifth of the words are gone (1833 to 1484 on desktop) and no control was removed. Every privacy statement stays (what goes to lutris.net and steamgriddb.com, the keyring, "nothing leaves unless you send it"). Phone toggle descriptions wrap to two lines instead of cutting off after one.

- **Profile**: picture, name, then handle.
- **Tracking**: recording rows first (detect, idle, login, other accounts, manual), then syncing, then the card buttons.
- **Display**: Reduce motion, covers and Lit by play read in that order after prompts.
- **Your week**: week start, weekly goal, goals and streaks.
- **Notifications**: release alerts, Time's up, recap, free nights, mismatches.
- **Privacy**: reports, cover lookup, then the public link right above what it shares.
- **Devices**: Sync now first, then Drive, folder, network, and the key codes last. The clock warning no longer repeats itself on the device row.
- **Help**: send a report, request a feature, then shortcuts.
- **Your data**: "Synced copy" said sync hadn't arrived yet; it now says it is encrypted and only runs once set up.

## Round 49: HoYoverse leaves the Stores list

Nenad: it isn't a store platform like the rest. The row is gone (16 stores). Local games stay in the Library, still count for a refresh when they are all you have, and no longer count as a connected store.

## Round 50: one home for sync, issues in the bell

Nenad approved the canvas page "Devices and Sync". Three rules: Update means the app, Refresh means stores, Sync means devices. Settings is setup and permissions; issues go to Needs you.

- **Devices** (`ShareDevices.tsx`, `DeviceRows.tsx`): device rows, Pair a device, one row that opens Sync. A row opens rename and forget.
- **Sync** (`SyncStatus.tsx`, `SyncRows.tsx`): Sync now, Pair a device, Google Drive, shared folder with Change and Stop, Same network, Add a computer, Advanced with Copy, Show code and Use another device's code. The device map and the list moved out or went; nothing you could do was lost.
- **Phone games**: under Tracking on every platform.
- **Stores**: one "Refresh all stores" in the status row; the Settings header copy of it is gone, and the command palette keeps it. No "games to review" warning: those were already in Needs you as Store hours.
- **Needs you** (`shell/useDeviceInbox.tsx`): sessions two devices both recorded, a device clock that is off, a missing sync folder, paused sync. Same-game decisions open the game card (`NeedsDecision appid`); two-game decisions open a sheet.
- **Tonight** (`screens/tonight/NeedsLine.tsx`): one line while something waits, not on TV.

## Round 51: panels move and resize again (2026-11-06)

- Overview was one panel outside the grid, so nothing on the first Year tab could move. It is now Days, Chapter, Where the month went, At a glance and Shelf balance, each its own panel. The phone keeps its single section.
- Resizing did nothing on a full-width panel: the row stretched it back to 12 columns because the next panel didn't fit. A resized panel now keeps its width, and the next panel moves up beside it when at least 280px is left. A resized panel alone in a row stays at its width.
- Resizing works from a 560px grid instead of 960px, with a floor of 280px per panel. The edge handle is always visible and lights up when the pointer is on it.
- Height still follows the contents. TV has no way to move or resize yet: that needs a pad flow, which goes on the canvas first.

## Round 52: Year reworked, panels resize in height, Tonight and Library tidied (2026-11-06)

Nenad approved the "Year panels" canvas page and asked for the same logic elsewhere, using the unslop pass. Moth has a real brand, so this was polish mode: tokens, type, embers and the month card stay.

- **Height:** a panel's bottom edge, the corner, or Shift+Up/Down sets a height the whole row shares, so rows stay aligned. `PanelGrid` sets `--pn-h` and `data-density`: `glance` under 260px (the answer only), `compact` under 420px (the chart scales to fit), `roomy` above. Opening a panel ignores the set size and shows everything, including the explanation. A panel that still can't fit fades at the bottom and opens on click. Helpers: `.pn-summary`, `.pn-more`, `.pn-extra`.
- **Explanations:** behind an "i" on desktop (`usePanelAbout`), shown whenever a panel is open, always shown on the phone.
- **TV arrange (`usePanelArrange`):** X picks up the focused panel, the D-pad moves it (left and right mirrored in right-to-left, as the grip's arrow keys are), Y resets, A keeps, B undoes. The TV never resizes: LB and RB do nothing while a panel is held (they would otherwise switch tabs) and sizes stay as the desktop set them. Year only: on Tonight, X and Y already belong to the queue.
- **Year tabs:** Overview hides chapter stats that repeat the card (`Chapter.stats_repeat_card`) and shows one line when one game topped every group (`ProgressStrip.same_top`). Time has full-width day dots and Your week as bars (`WeekBars`, `WeekdayCircle.fraction`; the phone keeps circles). Games has Records and Comebacks as compact rows. Collection and Taste lose their boxes inside boxes. Stores has aligned library rows (`LibraryRow.opened_label`) and status columns; `StoreCard.share_label` is now just the percentage.
- **Colour:** no hue gradients or glows on bars and lines. One accent per chart unless it has to tell series apart. Weekend bars stay teal because the legend says so.
- **Tonight:** the week's two game lists sit side by side and Untracked play loses its box.
- **Library:** panels stay fixed, by Nenad's decision. Installed is a column in At a glance. Installed and queue badges moved onto the cover, so names and stats read in full.
- **TV sizes:** Stores uses three columns, Records and Comebacks three, and the library rows have wider number columns.

## Round 53: style review fixes (2026-11-06)

Nenad approved the review's fixes and recommendations.

- **Period:** Time, Games, Collection and Taste now follow the period selector. In This month, Hours by month and Coming in, going out stay on the year, because a one-month chart of months says nothing, and their notes start "This year:". `Ctx::period_phrase` names the period in every string. `time::build` and `collection::build` take the year facts for those two charts. Standing still reads the year.
- **Colour:** the current month on Hours by month is solid amber again, as in the approved mock and matching Overview's strip. Week explanations now suit both the phone's circles and the desktop's bars.
- **Phone:** the backlog returns to its earlier layout. An agent's rules made the covers tiny.
- **Short panels:** `PanelCut` follows a list a panel cuts, says "+N more" and opens the panel. It measures the rows, because how many fit depends on the height. Used on Every game, HowLongToBeat, From shelf to screen, Where the month went and the Day by day list. Records and Comebacks go to three columns when compact, or under a 1100px grid, and otherwise share the row evenly whatever their count.
- **Type:** mono is for figures. Kickers, record values and other mixed labels use the body font with tabular numbers. Ticks are 12px. Store cards and rows get correct singulars from Rust.
- **Panel chrome:** resize marks are faint until hover. The grip sits in the panel's left padding and shows on hover or focus, so titles line up with content. This departs from v24 by Nenad's decision. Touch screens without hover keep it visible.
- **Checked, not a bug:** All time's "1.9h on average" reads correctly from the data. The review misread it as 19h.
- **Declined:** a slim month card outside Overview. Nenad keeps the full card on every tab, and the Rewind button keeps its month label ("Play August's Rewind") under This year and All time.

## Round 54: brand pass (2026-11-06)

Checked against the v24 tokens and Moth Lamp's rule: darkness by default, one light per screen, light means something. Text contrast already met the v24 minimum.

- **Light means something:** amber stays for live, primary and now. At a glance no longer uses it: its figures are violet for data and teal for Finishing. Its tone-tinted card backgrounds and the amber cover glow are gone. Store logos keep their own colour.
- **Language:** Sync means devices, so the Collection copy says "Moth read their store" instead of "store sync". "Window" became "period". "Peak hour" is in sentence case without tracking. A share above zero that would round to 0% reads "<1%". "4 of them on Steam" reads "all on Steam" when that is true.
- **Type:** the "Day 26 of 30" line uses the body font with tabular numbers.
- **Tonight:** Release radar's rows share the panel's height, so it no longer leaves a gap beside This week.

## Round 55: whole-app polish (2026-11-07)

Tonight, Library, Settings, the bell and the sheets on desktop, phone and TV. Year was reviewed in round 54 and changed only where shared rules reach it.

- **Word gaps:** Instrument Sans has a narrow space, so "At a glance" read "Ata glance" and "6 Oct · after" lost its gaps. The body now sets `word-spacing: 0.08em`, which reaches every screen.
- **Type:** mono stays for figures. Labels led by words use the body font with tabular numbers: Library card meta and count, "since 20:14 · Steam", "74% to credits", "+5.6h vs last week", radar days and the phone's found apps. This also fixes "Never played · ~5…" being cut off on desktop. TV All games meta wraps to two lines.
- **Spacing:** a panel's title sits 8px closer to its content, so they read as one block. Library's count sits beside the title, as the date does on Tonight and the count does on TV. The TV hint bar's 24 unit gap keeps it on one row.
- **Light means something:** only the first decision in the bell has an amber button, instead of all 13. Device marks in session rows are neutral, so PC no longer shows an amber tile on every row. The PC colour in charts and the game card is unchanged. Store bars under Library covers are dimmed to 60%, with their colours kept.
- **Settings:** connector status icons have a gap before their text. Disconnect and Connect now sit last in every store row, so they line up, with Stop refreshing before them. The SteamGridDB field matches Steam's, with "Paste your key" and "Save key".
- **TV Tonight:** the hero's buttons form two even rows, so Remove session no longer wraps alone.
- **Sizes:** small chips and notes go from 11px to 12px on desktop. Phone Library names and week labels go from 10px to 11px.
- **Copy:** two strings lost their em dash: "Moth saw Tunic running for 2h 5m. Which game is it?" and "Not installed yet. Install it from Steam first."
- **Bug:** on the phone, "+N more" under Where the month went had no panel to open, so it did nothing. `PanelCut` now shows the hidden rows in place when no panel is around it, through `data-all` on the list.

## Round 56: game card, List view and review fixes (2026-11-07)

- **Words:** "Pause refreshing" is now "Stop refreshing", Nenad's wording. It still shows on an experimental store that isn't connected. "Resume refreshing" is unchanged.
- **List view:** status and time now sit in fixed columns, so they line up from row to row, and the time uses the body font.
- **Game card:** "No details yet" no longer sits beside details that are there. The achievement lines stop repeating their labels: "Rarest: 2.0% of players have it", "Next easiest: 13 achievements that more than 20% of players have", "Latest: Unlocked 2 days ago". Merge lines read "Merging keeps the 40m from Mira's PC."
- **Review fixes:** word spacing now reaches buttons and fields, which browsers otherwise reset. The panel title's closer spacing moved to the head itself, so a hidden head no longer pulls content up. TV Tonight's two-row buttons apply only when there are four, so "Start {game}" can't overflow. The bell's amber goes to the first item with a primary action. A list opened with "+N more" cuts again when its rows change. The SteamGridDB button's accessible name contains its visible words. Dev fixtures follow Rust's action order.

## Round 57: panels that resize properly, Settings panes that line up (2026-11-07)

Nenad reported that panels would not get smaller, that bigger panels showed no more, that clicking should reorder them, that resizing and animation felt rough, and that Settings panes were uneven.

- **Grabbing:** a corner sits outside a panel's rounded hit area, so the press landed on the grid and selected text. `edge` now finds the panel from the pointer position, with a 14px grab zone inside the edge and 8px into the gap.
- **Getting smaller:** a row shares one height, so a row mate's saved height stopped a panel from shrinking. Resizing a panel now clears its row mates' saved sizes, and they take the columns left over. A freed row no longer pulls the next panel up beside a mate that can use the room. A growing panel takes columns from a mate in its row instead of dropping to the next row.
- **Smooth resizing:** while dragging, only the panel changes, once per frame, over its neighbours. An outline shows where it will snap, and the page stays still. On release the panel settles and its neighbours slide. Interrupted animations cancel first, so nothing jumps. The fade during layout changes is gone. Dragging to reorder swaps only past the middle of the target, which stops panels flicking back and forth.
- **Bigger shows more:** a panel 420px tall or 8 columns wide counts as big. `PanelFrame.more` then shows what opening shows: longer lists on This week and Release radar, the whole Up next list and the panel's explanation. Year charts now fill a taller panel instead of leaving a gap.
- **Click reorders:** an opened panel moves to the front of its tab with the others below it, scrolls into view, and goes back when closed. This order isn't saved.
- **Settings:** sections always stack in one column at one width, because the two-column grid gave them different sizes on wide screens. The menu pane and the content share one height, the last section fills any spare height, and the menu's items stay in view on long pages.

## Round 58: finish before a release (2026-11-07)

Nenad approved the canvas mock ("Finish before a release"). The data side is on merge-main. `PlanSection.release` carries all words and fractions, so TS only places them.

- **Choosing:** Finish by gets "A date" and "Before a release". The list shows wishlist games soonest first, each with its date, how far away it is and how the plan fares ("28 days to spare"). Games without a date show but can't be picked.
- **Chosen:** the cover, "Before Slay the Spire 2", the date and Change and Clear, then a track from today through the finish date to the release. `ReleasePick.tsx` holds the pieces. Late by and its callout are unchanged, and the track shows the overrun in coral.
- **Date moved:** a quiet note says it once. `mutations.releaseSeen` clears it after it has shown.
- **Date lost:** the last date stays, with "Slay the Spire 2 has no date now".
- **Phone and TV:** the phone stacks the row, with 40px Change and Clear buttons. On TV, "Before a release…" is one more Finish by chip that opens a second chip row, and focus moves to it.
- **Dev:** `?card=1205520&cardScene=release-moved` opens a card fixture by name.

The bell's "Release date moved" row is in too (`useReleaseMovedInbox`). It has no buttons, doesn't count as a decision, and goes once the card has shown the note.

## Round 59: an ordered grid, wide and compact bars (2026-11-07)

Nenad: "panels are always in a grid and ordered, I don't want gaps", with panels he can move up and down and resize while the rest adjust.

- **No gaps:** every row always adds up to twelve columns. Leftover columns go to panels that weren't resized, or else to the row's last panel, so a panel alone in a row fills it. This replaces round 53's rule that it keeps its width. Collapsed panels stretch to their row's height instead of leaving a hole below.
- **Moving:** a panel can be dragged by its whole title bar, including its title. Pressing and moving past 6px drags, and otherwise it's still a click. The grip and the arrow keys still work.
- **Wide and compact bars:** Day by day draws wide bars when each week's column has 28px or more, and compact dots below that (`data-bars`). Bars on Your week and the Overview strip no longer have a fixed maximum width, so they grow and shrink with the panel. The phone keeps its circles.

## Round 60: animation pass (2026-11-07)

Everything shares `styles/motion.css`: 120ms for controls, 200ms for overlays and 280ms for layout, on one easing. Motion is opacity and transform, apart from chart bar heights. `prefers-reduced-motion` and the Lite effects setting turn it off.

- **Screens and tabs:** a screen fades in with a 6px rise. Year's panels arrive with a short stagger on a tab change. Settings pages, Library's covers and list, and the filter pane fade in.
- **Closing:** `useExitGhost` keeps a copy of a sheet or dialog long enough to fade out, however it was closed, so nothing waits on the animation.
- **Controls:** buttons, chips and options change colour over 120ms, and buttons give a slight press. Chart bars grow to their new height when the period changes. Small popovers and explanations ease in.

## Round 61: clicking a panel (2026-11-07)

Nenad: a click makes a panel bigger with more information, other panels resize to fit, and another click returns everything.

- **Bigger:** an opened half or third-width panel takes 8 of 12 columns at the front of its tab, and the next panel sits beside it in the other 4. Full-width panels stay 12. When the panel area is under 960px wide, a panel opens to the full width, because the side panel would be too narrow. Year's charts grow taller while open, and the panel shows its fuller detail.
- **Back:** a click anywhere on an open panel closes it, except on its controls or chart marks, and everything returns to its place with the same animation.

## Round 62: saved views (2026-11-07)

Built from the approved mock, on the data side's storage at merge-main f7c747a9. `SavedViews.tsx` shows them on desktop and phone, `TvSavedViews.tsx` on TV, and `useSavedViews.ts` holds the state. Every word comes from `SavedViewsView`.

- **Using:** chips under the toolbar, each with its game count, worked out with the Library's own filtering. A click applies the view's filters, sort and Covers or List.
- **Changing:** with a view chosen and the Library changed, a violet dot appears with "Update {name}" and "Save as new". With no view chosen, "Save view" appears once a filter is on.
- **Managing:** the ··· on the chosen chip renames, moves left or right, or deletes, and Delete has Undo. Chips drag sideways to reorder, which calls `orderViews`. Name errors show under the field.
- **Phone:** chips scroll sideways at 40px, and naming opens a sheet.
- **TV:** large chips above the shelves; A applies. The Commands menu holds Save, Update, Rename, Move and Delete, and naming uses the TV keyboard.
- **Fixture:** the dev views now use real filter and sort keys. They had "backlog" and "hours", which matched nothing.

## Round 63: review of today's work (2026-11-07)

- **Phone saved views:** chips no longer shrink into each other ("All games" and "Short ones" overlapped).
- **Release radar opened:** its rows stack from the top instead of spreading over the height of the panel beside it.
- **Resize cursor:** leaving the grid clears the resize cursor and the edge highlight.

## Round 64: the phone suggests only games (2026-11-07)

Nenad: the phone suggested everything installed as a possible game, and it should just suggest games. "Games on this phone" now lists only the apps Android marks as games (`is_game`), and the Found row's icons do the same. "Not games" only dismisses the unticked games in that list, so other apps are never touched. The Found row hides when there are no games, which matches Rust's `found_count`. The canvas mock with an "Other apps" row was not built; Nenad asked for the automatic version instead.

## Round 65: colours in one place, the first step towards skins (2026-11-07)

Nenad: the general cleanup has only benefits. It changes nothing on screen.

- **`styles/palette.css`:** every raw colour the rules used, 53 of them, defined once in `:root` and never overridden. Names group by family and run from dark to light, for example `--p-night-*`, `--p-mist-*`, `--p-amber-*` and `--p-violet-*`.
- **Rules:** they no longer hold any hex colour. A colour that matched a token defined once in `:root` now uses that token, and every other colour uses the palette. Tokens that change under Lamp or high contrast were left alone, so those modes look the same. The `rgba()` values of known colours became `color-mix(in srgb, var(--token) N%, transparent)`, so a skin that changes a colour changes its transparent shades too.
- **Left as they were:** the three files copied from the design handoff (`moth-night.css`, `moth-lamp.css`, `moth-identity-v18.css`), and every custom-property definition, because those are already tokens.
- **Checked:** 66 screenshots across desktop, phone, TV, high contrast, sheets, dialogs and Rewind, taken before and after with motion and the clock frozen, match within 1.5%. That is the rounding of `color-mix` and the same as the noise between two runs before the change. The style test that bans amber on selected states also recognises `--p-amber-*`.
- **Next steps for skins:** 137 colours still written in TSX (Rewind and device marks), plus radii, shadows and motion as tokens.

## Round 66: themes in Settings, Night and Void (2026-11-07)

Nenad: themes are picked in Settings, "do night and void (black)", and Void should be "more monochrome, where highlight is silver instead of amber". Approved from the Themes page on the canvas; Ember was dropped.

- **Setting:** `theme` is a value for this device only, either `night` (the default) or `void`. It is stored like Screen and Effects, wears the "This device only" chip, is never synced or backed up, and reaches the shell through `DisplayPrefs.theme`. `applyDisplayPrefs` sets `data-theme` on the page for any theme other than Night.
- **Row:** a new `cards` row kind shows one card per choice, with a small preview and a line of text from Rust (`OptionChoice.hint`). The cards are native radios, so arrow keys, the TV D-pad and screen readers work the same way as with segmented rows. The chosen card gets a grey ring and a tick, never amber.
- **Void (`styles/themes.css`):**
  - A true black ground with darker greys.
  - Silver takes amber's job (now, primary, the lamp), and grey takes violet's job (data). The status and other colours are almost fully desaturated, but each keeps a slightly different tint and brightness.
  - High contrast still wins for dividers and greys.
  - The amber buttons, focus rings, tags and fields hard-coded in the three handoff sheets are restyled under Void; the sheets themselves are unchanged.
- **Effects:** the moth swarm and the drifting specks take their colour from the theme (`fx/glow.ts`), so Void sparks are silver.
- **Still amber in Void:** the Moth logo, which is the brand mark, and the colours written in Rewind's TSX.

## Round 67: an opened panel grows where it is (2026-11-07)

Nenad asked why a clicked panel jumps to the top. Round 57 had given the opened panel the first place in the grid; that is gone. An opened panel now keeps its place: on wide screens it takes eight columns in its own row, and its mates in that row share what is left.

## Round 68: the plan timeline on the phone (2026-11-07)

Nenad: the planning view was missing on the phone. Below 860px the Up next timeline used to hide its bars, ticks and date row, leaving only the list. Now each planned game keeps a thin bar on a second line under its name, with the finish flags and the Today line. The date row sits above the list; labels near the right end hang left of their tick, and below 480px every other date is dropped so they don't collide.

## Round 69: phone games on the PC Library (2026-11-07)

The phone filter chip used to show only on the phone, so a PC that had synced phone play had no way to list those games. The chip now shows on every device that has phone games. On a computer or TV it reads "On your phone" (`LibraryView.phone_elsewhere`), sits to the right of the header next to Add game, and its active-filter chip uses the same words.

## Round 70: Void gets blood red (2026-11-07)

Nenad: Void was too monochrome; "maybe some blood red". Red now does amber's job in Void: what is live, now and primary. That covers the recording dot and timer, Stop and save, the progress bar, today's bar and Today line, the month total, and the moth sparks. Its fill is `#d61f3a`, with white text on red buttons and `#ff7a8c` for red text on black. Data stays silver-grey, and focus rings are silver, so red only appears where something is happening.

## Round 71: Void polish, the event horizon, the Void logo, the splash fix (2026-11-07)

Nenad asked for Void polish and something "related to void" in place of the glowing moths, around the game card. Three live options went up as a preview (static arcs, event horizon, rift); he picked the event horizon, asked for it to be iterated on, and asked for the Moth logo to fit Void too.

- **Event horizon (`fx/Horizon.tsx`, maths in `fx/horizonMath.ts`):** in Void, `MothSwarm` draws this instead of moths, wherever moths appear: the recording cover on Tonight and in Library, the TV lit card and the avatar on the Year card. Specks spiral in towards the card's rounded edge (they fall faster as they get close, and the swirl lays them along the edge), heat from silver to red to white-hot, and vanish with a small flash on the rim. The rim itself is a soft red halo with a thin hot line that breathes, and two hot spots circle it slowly. It follows the same rules as the moths: nothing under reduced motion or battery saving, one frame on Lite, half the specks on Balanced.
- **Dust in Void:** the drifting specks on first run and Rewind are pulled in to the middle of the screen and fade there instead of drifting up.
- **Logo:** in Void the mark runs from pale silver at the head through silver to blood red at the base, with white-hot wing buttons. That covers the header logo (`--logo-0..3` on the SVG stops), the splash and the dot-built marks on first run and Rewind (`useMarkPalette`).
- **Colours written in components:** hex colours in TSX and the colours Rust sends for charts now go through `var(--k-<hex>, #<hex>)` (`components/themed.ts` for values from Rust). Night is unchanged; Void redefines each one as a silver, grey or red in `themes.css`. Cover glow rings use `--c-violet`. Store and device brand colours have no `--k` entry, so they stay true. The Before Moth hatch is silver in Void.
- **Year card in Void:** the foil border is brushed silver with one red glint, and the pink and violet washes are gone.
- **Splash fix:** the opening dot mark sometimes didn't animate. Every effect loop pauses while the window isn't focused (`data-away`), and a new desktop window often has no focus when it first paints, so the splash drew its finished frame and stood still. The splash's loop now runs while the window is shown but unfocused (`createLoop(..., { whileAway: true })`); it still stops when the window is hidden.

## Round 72: Void becomes a dark red theme (2026-11-07)

Nenad asked to go through everything in Void (panels, data, all of it), then said: "i guess its not monochrome theme its more of a dark red theme". He also said the panels should be darker and the charts should have more red. Two more notes: the horizon didn't follow the profile picture, and Rewind showed borders around its elements.

- **Ground and panels:** surfaces are red-black (`#090506`, panels a gradient from `#080405` to `#040203`) with dark red hairlines and rings. Every grey that had inherited Night's violet tint (text, the neutral ramp, `--p-mist-*`, rings, dialogs, scrims) is now neutral, so text reads silver-white.
- **Data is crimson:** the data colour that was violet in Night (`--c-violet`, `--color-accent-2-*`, `--p-violet-*`) is now a crimson ramp from `#2a070e` to `#fde8eb`. Day by day, hour of day, the week, month bars, session lengths and the genre lead all read in reds. The brightest blood red stays reserved for what's live and now: today, the current month and the recording. PC, which is Moth's own colour, is crimson (`--brand-pc`); store and console colours stay their makers'.
- **Colours written in code:** the handoff sheets' hard-coded rings, ghosts, hovers, inputs and dialogs have Void overrides. The Library status colours and the plan's finish flags use the `--k-*` values. Rewind's atmosphere, halos and the arrival bar read `--rw-*` triplets. Canvas particles (spark bursts, bokeh) pick a Void palette when they spawn, because canvas can't read CSS variables. Cover glow rings use `--cover-glow`.
- **Event horizon:** the specks fall into the host's own shape, or into a child that fills it, such as the avatar disc. Percentage radii are read against the box, so round things stay round. A host with no visible box, like Rewind's big numbers, gets the spiralling specks with no rim, hot spots or flashes, so nothing reads as a border. Rewind's moth hosts use the horizon in Void too.
- **Year card:** the foil is silver with a red glint, the washes are gone, and the genre lead tile is a red glass tile instead of a solid block.
- **Settings copy:** the Void card now reads "Near-black and dark red, with blood red for what's live."

## Round 73: Void rebalanced to black, silver and one red light (2026-11-07)

Nenad: the dark red version was "too red"; Void should be tricolour, "black, silver and red", with red as the accent "like amber is for moth version", the rest black and silver with lighter shades of red, and tasteful like Night. He asked whether Void should be red at all. The answer was yes, but only as its lamp.

- **The story:** Night is the moth and its amber lamp. Void is the night after the lamp goes out: black space, silver starlight for everything you've played, and one red light for what is live (the recording light, an ember). Silver does violet's job (data), and red does amber's job (live, now, primary). The Settings card now reads: "The lamp is out: black space, silver starlight and one red light for what's live."
- **Black:** panels are darker than in round 71, with neutral black surfaces (`#08080a`, panels a gradient from `#08080a` to `#040405`) and silver hairlines. The red-black tint from round 72 is gone.
- **Silver data:** the data ramp is silver again (`--c-violet` `#b8b8c0`, `--p-violet-*` and `--color-accent-2-*`). PC is silver.
- **Red:** full blood red `#d61f3a` only for the recording, the timer, Stop and save, primary buttons, today, the current month and the logo base. Red text and small accents use a lighter rose (`--c-amber-light` `#f4a3ae`). In Rewind, red replaces amber's glow, and the rest is dim silver.
- **Kept from round 72:** neutral text and greys, the handoff overrides, the horizon following shapes with no rim on text, and the theme-aware Rewind and canvas colours.
- **Each theme has its own effect, tied to its name** (Nenad): Night has moths around a lamp, and Void has the event horizon. A new theme needs its own named effect.
- **For later, the all-red palette as its own theme** (a working name could be "Blood Moon"): red-black surfaces (`#090506`, panels from `#080405` to `#040203`, hairline `#1c0c10`) and a crimson data ramp: `#2a070e`, `#4c0d1a`, `#5e1020`, `#741427`, `#9c1d33`, `#c42a42`, `#e0526a`, `#f08a9b`, `#f9c0c9`, `#fde8eb`.

## Round 74: three colour roles, and the highlight (2026-11-07)

Nenad: "in data, make relevant aspect red, so it draws attention there", then: "do that for moth theme as well, make it amber ... We have primary, secondary and higlight. hilight is amber for moth and red for void". This replaces the old rule that amber means only live, now or primary; amber is still never used for selection.

- **Roles:** primary and secondary carry the page and the data: violet and its dim fills in Night, silver and its dim fills in Void. The highlight marks the one point in a chart that matters.
- **Tokens (`styles/highlight.css`):** `--c-highlight`, `--c-highlight-deep`, `--c-highlight-light`, `--c-highlight-rgb` and `--c-highlight-ink` (for text on a highlight fill). Night maps them to amber; Void sets a lighter red (`#ef4f68`) than its live blood red.
- **Where the highlight goes:**
  - On Year: the biggest month, the best day of the week (bars and circles), the best week, the peak hour wedge, the largest part of the day (a new `data-top` on the parts list), the most common session length (bar and legend), the leading game where the month went, the top genre, the top store or tile, and the leading device.
  - On the game card: the busiest month.
  - In Rewind: the best day of the week, and the lit cell or cover.
- **New charts** mark their standout with `data-top`, `data-best`, `data-peak` or `data-common` and add a rule to `highlight.css`.

## Round 75: a game recording on another device (2026-11-08)

Nenad: build it "straight from v24" (phone mock 2a). When this device is idle and a paired device is recording a game this one isn't, Tonight's hero shows that game instead of the idle card.

- **Data:** `LiveStatus.elsewhere` (appid, name, start, device) gives the kicker and the clock. `TonightView.now.elsewhere` gives the progress (a `NowGame`).
- **Hero (`ElsewhereCard` in `screens/tonight/NowCard.tsx`):**
  - The kicker reads "Recording" and "on <device> · since HH:MM", with the clock ticking from `start`.
  - The cover is lit, with moths in Night and the horizon in Void.
  - The only button is "Game card". There is no Stop or Pause, because the session belongs to the other device. "Not this game?" is left out: a fix made on that device syncs back as a correction.
- **Phone:** the small card keeps "on <device>" and drops "· since"; "Game card" spans the row.
- **Refresh:** live status polls every 4s. Tonight reloads when the peer's game or start changes, and its usual 30s poll keeps the progress current.
- **Fixture:** in the dev build, `?scene=elsewhere` shows the scene.

## Round 76: a theme system (2026-11-08)

Nenad: "Create a system so thats easy for you to update when creating new themes". A theme used to be spread over a 315-line `themes.css`, `=== "void"` checks in five effect files, and preview tokens in `settings.css`. It is now four pieces, and everything else reads from them (see `app/src/themes/README.md`):
- **Colours:** `styles/themes/<id>.css`, one file per theme. It holds every token the theme sets and its Settings card preview. Night's file holds only its card, since its tokens are the `:root` defaults.
- **Effects:** `themes/<id>.ts`, a `ThemeSpec` with the effect, dust, glow, speck, logo ramp (`rampOf` stops), sparks and bokeh. `MothSwarm` picks its effect from `EFFECTS`; Dust, SparkBurst, extras and `glow.ts` read the spec instead of checking the theme by name.
- **Registry:** `THEMES` in `themes/index.ts`, and `styles/themes/index.css`.
- **Card copy:** stays in Rust (`settings_view/groups.rs`).
- **Contract test (`themes/themes.test.ts`):**
  - Settings offers exactly the registered themes.
  - Each theme has its card preview and a high-contrast block.
  - Each theme sets every token Void (the reference theme) sets, including all five highlight tokens.
  - Each theme's canvas colours are valid.
- **Scaffold:** `node scripts/new-theme.mjs <id> <Name>` copies Void, registers the theme, adds a TODO card in Rust, and prints the remaining steps. Tried with a test theme and reverted; its only failing test was the Rust card list, which is the reminder to regenerate the fixtures.
- **No visual change:** before-and-after screenshots of Settings, Tonight, Library and Year, in Night and Void with canvases hidden, are identical except for the "since" time in the test scene, which comes from the clock.

## Round 77: the Void rim touches what it rings (2026-11-08)

Nenad, looking at the paid-Void draft: "there is a gap between red user image and void effect", "same with game card on tv mode", and "make that round border of effect a little bit thicker". The gap was in today's Void too, from two bugs in `fx/Horizon.tsx`:
- **It drew round the host, not the box it chose.** `shapeOf` picked a child that fills the host (the Year card's avatar ring) for the corner radius, but the rim was still drawn on the host's own edge, 8px out. `shapeOf` now returns that child's position and size, and `edgeAt` takes the box origin. A child counts from 75% of the host (was 80%).
- **It measured in screen pixels and drew in CSS pixels.** TV zooms the page and the avatar is scaled to 0.8, so the rim was stretched about 20px outward on TV and pulled in on the avatar. The host is now measured with `offsetWidth`/`offsetHeight`.
- **Thicker rim:** the bright edge line went from 1px to 2px and the band inside it from 4px to 6px, slightly brighter.

The paid-Void draft itself (frames, silver figures, splash, locked cards, Dawn) is on the canvas's "Void, paid" page, waiting for Nenad's yes; it changes no code.
- **Avatar ring (follow-up):** Nenad: "on profile there is still gap between void effect and profile picture". The Year card's picture sat 4px inside its ring with a 3px panel-coloured outline, leaving a dark band. In Void the picture now fills the ring (`.yr-avatar-disc` at 10px, 84px, no outline), so picture, ring and rim touch.

## Round 78: Void's high contrast kept Night's violet dividers (2026-11-08)

Found while measuring the paid-Void draft. Void's high-contrast block didn't set `--color-divider`, `--c-hairline` or `--c-divider`, so dividers in Void with high contrast on fell back to Night's violet `#4a4560`. They are now neutral (`#46464e`, `#3a3a40`). The theme contract test now checks that each theme's high-contrast block sets every token Night's high contrast sets; it failed on Void before the fix.

Measured on the draft and today's Void: every visible text element on Tonight, Library and Year, on desktop and phone, normal and high contrast, meets WCAG AA (4.5:1, 3:1 for large text).

## Round 79: Void, the full identity (2026-11-08)

Nenad approved the paid-Void draft after five review rounds on the canvas ("Void, paid" page) and asked to fix the last issues and build it. Everything is in `styles/themes/void.css` (the "Void identity" section) and `themes/void.ts`; no component changed for it.

- **One red light:** red marks only what is live (Stop, Pause, the recording dot, the playing game, the horizon rim) and each chart's single highlight. Primary buttons are silver when nothing is live; Needs you, counts, badges, store strips, statuses (silver steps, red for Playing) and the Up next "Today" line are silver or grey.
- **Shape:** everything is square (2px). Panels, Year tiles, the month card, Settings, the game card and the phone live card are frames with silver corner ticks (`--void-frame`); the ticks draw in on hover (`@property --void-tick-len`).
- **Readouts:** silver clock and hero figures; Tonight's progress is a 2px line with one red point.
- **Rewind is the celebration:** the opening number stands in front of an event horizon (a tilted ring of light, white core and red falloff) over a star field; Rewind's own canvases, glows and sparks stay on in Void's colours.
- **Generated covers** (games with no art) take the theme's palette: `ThemeSpec.art` (`ArtPalette` in `brand/art.ts`). Night's palette is unchanged; Void's is greys with a silver and red moth.
- **Motion:** a 180ms blink through black when a screen opens; the horizon greys on pause; the corner ticks draw in. All off with reduced motion.
- **Fonts never change** (Nenad): no type rule in any theme.
- **Checks:** the built Void matches the approved draft screenshots within 0.4% of pixels (particle noise) on every screen; Night before and after differs by under 0.02%. Every text on Tonight, Library and Year, desktop and phone, normal and high contrast, meets WCAG AA. vitest 2113/2113, tsc -b and eslint clean.
- **Not in this round:** the real star-field engine for Rewind and the paid-pack move (THEMES_SPEC build order), and the splash and locked-card images.

## Round 80: Void complete (2026-11-08)

Nenad: "do the rest, i want this complete so we can move forward with next themes".

- **Rewind star field:** a new canvas, `fx/Starfield.tsx`: twinkling stars that turn slowly, one still frame under lite effects, power saving or reduced motion. The backdrop behind Rewind is now a theme choice, `ThemeSpec.backdrop`: `{ kind: "aurora" }` (Night) or `{ kind: "stars", colors }` (Void; the first colour is the rare bright star). Void's static CSS stars are gone.
- **Splash:** in Void the splash halo is a tilted ring of light that closes in while the dot logo forms (CSS on `.m-splash-halo`; still under reduced motion).
- **Empty states:** a grey ring with nothing in orbit before the message (`.tn-empty`, `.lb-empty`, `.yr-empty`, `.m-inbox-empty`).
- **Theme cards with a licence** (THEMES_SPEC): a card can be `owned`, `locked`, `ending` or `expired`. Locked and expired show a lock, a faded preview and their status line and cannot be picked; ending stays pickable with "Ends on …". The fields (`licence`, `status`) are agreed with d7, who adds them to moth-core's settings view; until then they are optional extras on `OptionChoice` and the dev build shows them with `?licence=locked|ending|expired`. Copy comes from Rust.
- **No Night flash on launch:** display prefs now apply in a layout effect, before the first paint, so a Void user never sees one frame of Night.
- **Dev:** `?theme=<id>` starts the fixture build in that theme.
- **For the next themes:** `scripts/new-theme.mjs` now renames every `void-` name (keyframes too) and lists the art palette and Rewind backdrop; the README's steps cover the identity section, art, backdrop, high contrast and the screenshot list. Tried with a throwaway theme and reverted; only the Rust card list failed, as intended.
- **Last review fixes:** the phone Up next "Today" line and label are grey (the playing row stays red), the "Found on this phone" icon is silver, Rewind's "By store" bar is silver steps throughout, and the horizon glow inside Rewind is at half strength so it hugs the cover and pie instead of hazing the slide.

## Round 81: Arctic, the first light theme (2026-11-08, draft for Nenad's review)

Nenad: "i want freeze effect on the game card", then "remove icicles and iterate on effect, looks better", then "do it".

- **The effect, `fx/Frost.tsx`:** the live game's card freezes over. Fern frost (stems feathered with side shoots at sixty degrees) creeps in from the edges over about three seconds and gathers in the corners; short rime bristles out past the edges; a frosted crust and a cold blue tint sit under it; a glow breathes round the card, a band of light sweeps across the ice, frond tips sparkle, ice dust drifts off the edges, and every few seconds a fresh frond crackles in with a flash (at most fourteen, so the art stays visible). Lite effects draw it once and stop. Icicles were tried and removed.
- **The theme:** `styles/themes/arctic.css` and `themes/arctic.ts`, made with `scripts/new-theme.mjs`. The palette began as Void's values inverted into ice, then every role was set by hand: ground `#eef5fb`, white frosted-glass panels with a rime along the top edge and a soft blue shadow, deep-navy text (`#0a1b3d`), cobalt primary (`#1f5fd6`) with white text, cyan and mint data, aurora-violet highlight (`#5b3fd0`), and status colours spread across that range (cobalt, cyan, teal, violet, slate, rose). Nenad asked for "more dynamic range of colors", so the frost's own colours (deep cobalt edges, cyan, violet, mint) were taken into the whole theme. Rounded corners as in Night. Screens open out of a short frost blur; Rewind is polar light with the number in deep ice; the empty state is one ice crystal.
- **Light-theme fixes:** Night's sheets hard-code dark glass in a few places (Year card foot, the phone badge on tiles, tags, phone and TV scrims); Arctic overrides each one (see the themes README, "Light themes").
- **Card copy (Rust):** "The lamp is frozen in: white ice, cobalt and aurora light, and frost that grows over the game you're playing"; the theme test in `settings_view/tests.rs` covers it.
- **Rewind:** Nenad: "rewind frost effect should be on edges of the screen not in middle". Arctic's `ThemeSpec.rewindFx: "frame"` puts one frost frame round the whole screen, behind the slides, and turns off the per-number and per-cover effect in Rewind for this theme only.
- **Year month card:** Nenad: the foil card "doesnt pop out like on void or moth version" on the light ground; a dark navy card was tried and rejected ("dark blue now doesnt fit the whole theme"). It stays light, with a 3px aurora foil edge (teal, cyan, white, cobalt, violet), mint, cyan and violet light inside, and a cyan and violet glow under it.
- **Profile picture:** the frost fitted the avatar's 104px box, leaving a gap round the 88px picture. Frost now fits the host if it is rounded, otherwise the first rounded child at least three quarters of the host's width, so it hugs the visible picture or cover.
- **Review rounds (three fresh reviewers, fixed between rounds):** round 1 found the frost recompositing every layer each frame, the full effect on 7px badges and buttons, text below AA on the light ground, leftover Void-inverted colours (accent ramp, logo, gradients), 71 overridden CSS declarations, stale docs and dead draft code. Fixed: the static frost is cached and only the moving glints redraw, the sheen runs only on the full tier, hosts under 48px get one still frame, canvases are released on unmount; teal, cyan, slate, rose and placeholder darkened to AA with darker values in high contrast; the ramp and gradients rebuilt from cobalt; overridden CSS removed; the flier draft lost its unused frost branch and the shared flight helpers moved to `fx/flight.ts`.
- **Checks:** moth-core 2206 tests, vitest 2122/2122, tsc -b and eslint clean. Screenshots of Tonight, Library, the game card, Year, Rewind, Settings, phone, TV and high contrast reviewed.
- **Round 2:** the share card in Rewind still drew its own frost over its text; the full-screen frame held six screen-sized canvases at DPR 2 and rebuilt on every resize tick; three button rules and the dialog background were left over from Void (the dialog one flattened the first-run and Rewind backgrounds); this log had a broken bullet. Fixed: the share card follows `rewindFx`; effects take an `over` prop, set only where the host is art (covers, Tonight's live card, the first-run covers, the profile picture, the Rewind frame), and Frost on any other host sits behind its content without the cold crust; hosts over 500,000 px² draw at DPR 1 without bloom or sheen; resizes are debounced, and when the host resizes Frost also refits to a moved or re-rounded child; the dead rules are gone and the dialog rule skips `.fr-root`, `.rw` and `.cb-layer`.
- **Round 3:** excluding `.fr-root` from the dialog rule let the handoff's dark dialog glass through, so first-run opened near-black with navy text; TV's lit cover still had its frost behind the art; `--c-violet-deep` was the pale inverted value, so switches looked the same on and off and two Year chart series nearly vanished. Fixed: Arctic paints `.fr-root` and its step gradients itself, `TvSwarm` passes `over`, `--c-violet-deep` is `#5a3fc8`; unused `.tag` rules removed.
- **Skin review:** selected tabs and chips used Void's grey; now Year's tabs get a white chip and every other selected state a light cobalt tint with a cobalt ring. The game card's header art is cooled to ice; the phone's current tab is cobalt with a short aurora line; the card copy now reads "white ice, cobalt and aurora light". Comparing with Night and Void showed Arctic had flattened Tonight's week chart (today and the planned day lost their look); today is cobalt again, other days cyan, the planned day dashed.
- **Rewind frost alive:** Nenad: "is frost animated on rewind?" It barely was (growth, tip sparkles, an occasional frond; the sheen was off and the dust drifted off screen). Now the sheen sweeps at quarter resolution, ice dust drifts inward from the edges, and every slide change crackles in a fresh frond (`MothSwarmProps.pulse`, set by Rewind's player).
- **Whole-theme review:** a fresh reviewer and a screen-by-screen pass (desktop, phone, TV, high contrast, search, Needs you, Settings pages, Year tabs). Fixed: Year's treemap names, highlight bands and swatch rings were white ink on the light ground; TV's Coming back layer still took the handoff's dark dialog glass; the session-length ramp had three greys then two near-equal violets (now a light-to-deep violet ramp); Disconnect lost its coral to the theme's ghost-button rule (also in Void); Not started was 1.4:1; the Rewind frame no longer keeps off-screen rime and halo layers, and on a phone its ferns reach half as far.

## Round 82: Arctic, every app state (2026-11-08, draft for Nenad's review)

Nenad: "Have you done all the app states in arctic style like you did for void?" Not to the same depth, so a full pass: the visual audit (`scripts/visual/audit.js`, all 29 scenes at desktop, phone and TV, run from a scratch copy that adds `?theme=arctic`) plus paused, elsewhere, deadline-late and four-lane Tonight, empty library, empty and thin Year, thin Rewind, the update item, the sync strip, every first-run step and its no-stores, store-failed, importing and huge cases, and the phone.

- **Fixed:** frost on a non-art host (the first-run Continue button) drew ferns in a box round it; on hosts without `over` Frost now draws no ferns, only a soft rounded cold glow and drifting ice dust. On TV the lit cover only freezes over while it is recording; a focused cover that isn't playing gets the glow and dust. The local-store initial was 3.5:1 and now uses `--c-text-3`.
- **Checked, already right:** the paused card (frost desaturates), the header's live pill, Up next's Today line, the cool pool under the live cover, the store bar and Found on this phone, dialogs and sheets (log, timer, hide, remove, Your Rewinds), toggles, the share slide, first-run's cover wall and backlog card.
- **Not theme bugs (same in Night):** on TV the Needs you popover's rows overlap, and on TV Rewind's "@handle · your August" line sits above the top bar. The audit's tap-target notes (panel grip, Library quick buttons) are layout, also in Night.

## Round 83: Sweetheart, the pink theme (2026-11-08, draft for Nenad's review)

Nenad: "start on pink version, i want absolute polish", then "make it more pink", "panels should be pink as well", "maybe sweethearth theme".

- **The effect, `fx/Hearts.tsx`:** see "Rounder, its own effects" below for where it ended up: a sugar ring of glitter, heart sprinkles and floating hearts round and behind the live cover, with a heartbeat glow and now and then a big heart that rises beside the card and pops; round Rewind's numbers, hearts and sparkles that burst once as the number lands. Hosts that aren't art get a few floating hearts without the glow, and Rewind's numbers and covers (`MothSwarmProps.orbit`) get the orbit; lite effects draw it once, and a tiny host like the bell badge gets one small heart.
- **Shared code:** Frost's helpers (`roundRect`, `layer`, `hostShape`, `rnd`) moved to `fx/cardFx.ts`, joined by a new `edgePoint`; the leaves draft lost its hearts branch.
- **The theme:** `styles/themes/sweetheart.css` is Arctic's light-theme CSS recoloured by a script (role colours pinned to a chosen palette, everything else turned pink in OKLCH), then tuned. Ground `#ffdcec`, pink sugar-glass panels `#fff0f7`, berry text `#4a0b2e`, raspberry primary `#c4125f`, bubblegum data, deep-berry highlight `#9e0e66`; statuses spread in hue and lightness so they keep their meaning: Playing raspberry, Up next violet, Finished green, Endless deep plum, Set aside greige, Dropped dark brown. Fonts unchanged.
- **Card copy (Rust):** "Sugar and hearts: blush pink, raspberry light, and glitter that glazes the game you're playing".
- **Pass:** the visual audit at desktop, phone and TV (no theme findings; only the shared tap-target notes), plus paused, elsewhere, late, empty, thin, update, sync-strip, every first-run step and the phone.
- **Review round 1:** three Year chart series were the same magenta, Settings' good and late chips and the Library statuses blurred together, and `--c-pink`, the neutral headings and the placeholder were just under AA on the pink ground. Fixed: series and statuses spread across raspberry, violet, green, plum, greige and coral (closest pair now 0.08 apart in OKLab); text colours at 4.9:1 or more, with darker values in high contrast; README order fixed.
- **Review round 2:** the late health chip (`--c-pink`) matched the plain text colour and, for red-green colour blindness, the good one; Library statuses shared one lightness; Not started, the card's device legend and a Year series were under 3:1; selected segments and tabs showed only a faint ring; the week chart's other days were too pale. Fixed: late is amber (`#9a4f00`, 4.8:1 on the ground); statuses in lightness tiers (light Not started, mid Playing / Up next / Finished, dark Set aside / Dropped / Endless); Year series spread so no pair is closer than 0.09 in OKLab; legend and series colours raised, with high-contrast values; a deeper pink chip with a berry ring marks the selected option; week bars start at bubblegum.
- **Review round 3:** the Rewind share card took the light theme's berry and navy inks on its own dark ground (Arctic too); Year's session-length ramp ran light, lighter, dark; the Year series and card "extras" pink sat at 2.8:1 and next to the copy pink; Rewind's PC pie label was 3.4:1. Fixed (the ink part since replaced by the per-theme share card below): `.rw-card` kept Night's light ink in both light themes; the ramp rises in lightness; that series is a dusk blue (`#2f6f9e`, 4.7:1); `--brand-pc` is `#b4657f` (4.8:1 under the slice ink).
- **Rounder, its own effects:** Nenad: "make corners even more round soft and bubbly … on panels, buttons, everything", "rewind for pink version shouldnt be copy paste from artic", "game card, make effect go around the card, not the inside". Sweetheart's radius tokens and shape rules make buttons, chips, tabs, inputs and bars full pills, panels 30px, covers 14px. The cover effect is now a sugar ring round the card and behind it (glitter, heart sprinkles, hearts floating off its sides, a big heart rising beside it), so only Arctic's card is covered. Rewind drops the screen frame: hearts and sparkles circle each big number and cover and burst once as it lands. Sparkles and the glitter's soft bloom paint normally on the light ground (the additive blend washed them out); the bloom runs on the full effects tier only.
- **Share card per theme:** Nenad: "make share card really different depending on a theme, add those effects to the share card image". `share/theme.ts` `CARD_STYLES` gives each app theme three looks in its colours, its ink, corner radius, logo colours and effect; `share/deco.ts` draws the effect (Night's lamp specks, Void's stars, corner ticks and red horizon ring round the number, Arctic's frost from the edges, Sweetheart's glitter border and hearts) from a seeded generator, used by both the saved PNG and the preview's canvas, so they match. Arctic and Sweetheart cards are light with dark ink; Void's is square.
- **Review of all changes:** Void's preview ring was measured mid-animation and before fonts loaded (now measured in one coordinate space and repainted when fonts load and the card's pop ends); the light cards' big-number gradients ended below 3:1 (each now ends at 4.5:1 or better on its base); the hearts made a blob on the 7px bell badge (one small heart now); HeartsCanvas ignored `behind`; the PNG's ring ran past the card edge (clipped to the inner box); tests added for the card styles, the seed and the effect drawing.
- **Sweetheart review:** the ring now follows a round host's circle (the profile picture, Rewind's #1 badge) and scales with the cover's size, so small covers don't spill onto the title; the search field lost its inner box (Arctic too); the Tonight progress track is visible against the ground; the card sheet's tabs, slot buttons and status chip are pills like their tracks; the card head clips the effect inside the sheet; the orbit's top half hugs the digits, clear of the line above; "late" is berry-orange `#a8301a` instead of mustard; the bell badge gets a 12px heart; the effect lost a duplicate full-size layer and some dead code.
- **Review of everything, and against the other themes:** the theme sheets' Rewind number gradient also hit the share card's number, so the preview ignored the chosen Look and showed Void, Arctic and Sweetheart numbers that didn't match the saved image (fixed in all three); the phone You rows had each become a pill; the card sheet's ring is capped at 10px (`--hearts-reach`) so it stays inside the sheet and off the status chip; only near-square round hosts count as circles; leftover branches in the leaves draft removed. Compared with Night, Void and Arctic, Sweetheart's Rewind hearts gathered in a line under the number; they now orbit it in a ring of glossy hearts with sparkles on the same ring, after one burst as it lands.
- **Final review:** the orbit now runs only where Rewind asks for it (`orbit` prop), fits inside the host, and falls back to the host box when there's no number (TV paused covers and first-run had half-rings beside them); lite effects place the still hearts round the number; the share card's big hearts stay in its top-right corner and edge hearts keep off the text column; the TV cover's ring is capped at 18px so it stays off "Back" and the recording pill.
- **Arctic Rewind moment (draft, on the canvas for a yes):** Arctic's numbers and covers now get six-armed snowflakes falling round them, between the number's top and bottom, swaying and turning, with a burst of ice shards as the number lands (Nenad turned down a ring of flakes circling the number: "make them fall down around numbers"); the screen-edge frost frame stays. `rewindFx: "frame"` now adds the frame instead of replacing the per-number effect.
- **Polish pass, every theme:** Nenad: "polish all themes". Three reviews walked every screen and state in Night, Void, Arctic and Sweetheart at desktop, phone, TV and high contrast. Night had nothing of its own. Shared: the PC device mark ignored the theme (`BrandLogo` now uses `brandColor`); the card sheet and the phone Up next drew a stray panel frame in the three paid themes; the Achievements number skipped each theme's gradient; the real empty screens (`.lb-zero`, `.yr-empty-card`) now get each theme's mark (Void's ring, Arctic's crystal, Sweetheart's sugar crystal) instead of the filtered-results line. Void: highlight labels black on the light red, first run's red text a step lighter, the support button silver, square avatar, switches, queue covers and You page, status greys spread and Not started outlined, one search frame, distinct share looks (silver Dusk, red Ember, white Aurora), duplicate rules removed. Arctic: data colours moved off violet so the violet highlight stands out, white live dots and a navy shadow tint, frosted Rewind slabs, a white switch knob on cobalt, phone Year tabs as white chips, a thinner Rewind frost frame, snowflakes only beside the number, the share card's frost off the stats. Sweetheart: a white knob on a raspberry switch, side sheets round on their open edge only, the Titles figure in the berry gradient, the heart orbit kept off the text below, Steam's bar tinted pink, smaller rings on Library tiles and the phone and TV card head, readable disabled Rewind button, every status and legend colour at 3:1 or more.
- **Shared fixes (every theme):** "Add a game", the empty Year note and "Add missed time" now come from Rust (`LibraryTexts.add_game`, `OverviewView.empty_note` and `add_missed`); the Needs-you suggestion chip stays on one line; Rewind's weekday values sit above their bars, so a 0h day no longer overlaps its label.
- **Waiting on:** Nenad's yes before it is committed.

## Round 84: Rewind redone for Arctic and Sweetheart, no confetti (2026-11-09, draft for Nenad's review)

Nenad: the profile picture didn't line up with the settings button; Arctic's Rewind snowflakes "look bad" and were cut off by a square box, "I want freeze effect to really get into the screen"; share look names were the same in every theme; the Moth dot logo at the end of Rewind was "too heavy and slow"; the Achievements number sat in a block; for Sweetheart "rewind effects are lame", "remove confetti from the whole app", "I don't like hearts going around", "make hearts 2D … glow and sparkle"; the phone Library list looked broken in every theme.

- **Header:** the profile button is 40px like the bell and gear beside it (it was 34px).
- **Arctic Rewind:** the snowflakes and the ice-shard burst are gone; the frost from the screen edges reaches much deeper (`D` up to 20% of the short side, 170px) and keeps cracking in on every slide.
- **Sweetheart Rewind:** `rewindFx: "frame"` too. Glitter and heart sprinkles gather in from the screen edges and flat glowing hearts drift up from the bottom across the whole screen, a few more on every slide. No orbit, no bursts.
- **Hearts everywhere:** flat, all one hot pink with a soft pink glow and a white sparkle that flashes now and then; the big heart that popped into small ones (the confetti) is gone, as are all landing bursts. `MothSwarmProps.orbit`, `digitRing` and the snowfall code were removed.
- **Share looks:** Rust copy gains `ShareCopy.theme_looks`: Void Starlight / Red giant / White dwarf, Arctic Glacier / Twilight / Polar, Sweetheart Candy / Peach / Lilac; Night keeps Dusk / Ember / Aurora.
- **End of Rewind:** the dot logo uses fewer, larger dots (`gap` 5.2) and assembles about twice as fast (`DotForm` `pace`).
- **Achievements:** the themed gradient on that number was painted as a block; it is now clipped to the digits in Void, Arctic and Sweetheart (and the Titles figure in Sweetheart).
- **Phone Library list:** the select box's 40px minimum pushed it over the cover; it is a 24px box with a larger invisible tap area, rows keep a right margin, and Sweetheart's pill rule no longer turns list covers into ovals.
- **Then:** Nenad: "void need also new names", "pink one need more, its lacking compared to others, make hearts pink, one color". Void's looks are Starlight / Red giant / White dwarf. Every heart in Sweetheart is one hot pink (`#f0247f`) with a pink glow, on the cover, in Rewind and on the share card. Sweetheart's Rewind is fuller: deeper glitter and more heart sprinkles round the edges, a soft pink glow in from the edges, more hearts rising (eight more on every slide) along the left and right fifths of the screen so the content stays clear; Rewind's podium and timeline slabs are pink glass instead of white.
- **Review:** the deeper frost multiplied its fronds (over a million segments on an ultrawide, a 1.4 s hitch and about 4 fps); deep screen frost now uses coarser, thicker fronds one branch level shallower (`grain`) from more seeds, tips are capped at 1,500, and once grown a full-screen frost redraws at half rate without the sweeping shine (17.8 ms a frame at 1920×1080 against Night's 16.7), and on phones the frost and the heart lanes stay near the edge. The end logo's `pace` now speeds only the fly-in, not the idle twinkle afterwards. Lite effects skip the stray still hearts in full-screen mode.


## Round 85: goals ("Beat it before it's out"), Playnite report, status rim, Coming up (2026-11-09, mocks)

Dev-only mocks, no product code: `app/src/mock/` (`/mock?page=goal|import|calendar&state=…&theme=…`, and `?mock=rim-a|rim-b|goal-card|goal-card-none|goal-card-set|goal-radar` on the real app, wired in `main.tsx` behind `import.meta.env.DEV`). Boards on the design canvas, pages "Import, status rim, calendar" and "Beat it before it's out".

- **Approved (Nenad, 2026-11-09): goals.** Nenad: "create also in tonight a panel where i can select a game or dlc coming up and set a goal to beat a game", then "keep progress bar but those achievements you can drop, rather show stats", "let me make multiple goals as well", "you should be able to set a game or dlc as a goal from there for sure". Approved: the "in between" panel (`state=mid` / `mid-live`) and the card mocks.
  - **Tonight panel:** one goal in full: game (+ "once more" for a new run), what it races (release or date), main / + extras / everything length, days left; a bar that fills with play, quarter checkpoints and a flag at the end, growing live with a "+2.1h tonight" bubble; six stats (hours to go, h/week needed + min a day, your pace since the goal began, the date you'd finish at it, hours and sessions this run, this week against the target); the weeks of this run against the needed line; one sentence (on track N weeks early / N weeks late and the pace that makes it); Play now, Put it first in Up next, Change goal, Stop. Under it "Your other goals": a row each with bar, on track / late / no date, and pace; clicking one shows it in full; New goal.
  - **Goal replaces Finish by.** On the card the Finish by row becomes Goal (small bar, days left, hours to go, what this week needs, "Open in Tonight's goals", Change, Clear). The late line and Move to the front stay. No goal: "Set a goal" opening inline (By: a date / before a release, the release picker; How: finish my run / a new run; How far: main / + extras / all with HowLongToBeat hours; the pace preview; Set goal / Cancel).
  - **Up next stays order only.** A goal never reorders it; Up next shows a small "Goal · N days" flag; the goal's "Put it first in Up next" is the bridge. Release radar rows get "Set a goal" beside Add to Up next / Alert me.
  - The hunt version (milestones, weekly ring) and the plain first version stay on the canvas for reference, not to build.
- **Decided (Nenad: "do what you think its best choice", 2026-11-09):**
  - **Playnite import report as mocked** (`page=import`, states report / empty / error / help). The help steps are placeholders until checked against Playnite's real export menu.
  - **Status rim A:** a 4px status-colour bar along the bottom of the cover (Library tiles and list rows), from the `--status-*` tokens. Rim B, the ring, is dropped: it fought the theme cover effects.
  - **Coming up, built:** the Release radar's "See all upcoming" opens a month-grouped list of wishlisted games and DLC for owned games (months, "Later in <year>", "No date yet"), with All / Wishlist / DLC filters. It reuses the radar rows, including "Set a goal".
- The "Not on Wi-Fi" pairing popup was checked in all four themes and needs nothing.

## Round 86: Christmas, the fifth theme, and the theme checklist (2026-11-09)

Nenad: "continue on christmas and … coffee cozy theme", then for Christmas: "green main and red/gold highlight", "iterate on lights … more defined and readable", "make buttons red and keep highlights gold", "lights effect should be more complex", "make data highlights red, it needs more red to be christmassy", "every data in a panel, highlight is red, notification red, so do whole pass and do greeting card style", "Do it".

- **Theme checklist:** Nenad: "create a list of checks so that we gain more time doing less revisions". `app/src/themes/CHECKLIST.md` lists every bug and revision from Void, Arctic, Sweetheart and now Christmas, in build order. The themes README and `scripts/new-theme.mjs` point to it. The script now adds a new theme's Settings card after the last one (it used to land after Void).
- **Christmas** (`styles/themes/christmas.css`, `themes/christmas.ts`): "Christmas Eve: pine green, cranberry and gold, and fairy lights strung round the game you're playing".
  - **Colours:**
    - pine night ground;
    - green only for what's live (timer, Recording, progress, today);
    - cranberry red for buttons, every data standout and every notification (bell badge, Needs you line, card alerts, Settings badges);
    - gold for decoration;
    - snow for data;
    - finished games in cream.
  - **Shape:** a greeting card. Panels, dialogs and the Year month card get 6px corners and a double gold line; controls, chips, inputs and covers get 4px corners. Selected states get a gold rim. A ribbon line stays only on the month card and the phone's live card.
- **Lights** (`fx/Lights.tsx`):
  - a pine garland with snow, around the live cover;
  - C7 bulbs in a fixed order on a twisted wire;
  - baubles, holly and a star;
  - five light patterns crossfading every 8–10 s.

  In Rewind it hangs as a frame of swags along the top and sides. It costs about 0.4 ms a frame at 1920×1080.
- **Share card:**
  - `CARD_STYLES.christmas` with a `garland` decoration: swags of bulbs across the top, baubles, holly and a gold double line.
  - Looks named Evergreen, Cranberry and Snowfall in Rust (`ShareCopy.theme_looks`). Snowfall is a dark ice-slate card, because a card's text colour is per theme, not per look.
- **Pass:** every screen and state, desktop, phone, TV and high contrast, first run, dialogs, every Rewind slide, and the visual audit with `theme=christmas`. Theme findings fixed: secondary text raised to `#b3bfb5`, a slate bar label at 4.7:1, a leftover violet in the hex map, lights dimmed on a paused card, a gold box on the phone's Up next sort button, the Year card's own radius, and Rewind's #1 sticker and best month in red. The remaining audit notes (panel grip and Library quick-button tap targets) also show in Night.
- **Void fix:** Void's `.cd-play` width rule overlapped the phone card's Up next and Log time buttons; it now applies on desktop only.
- **Coffee:** drafted, kept out of this commit until Nenad says yes.
- **Then (Nenad: "recording bar should be red, review the whole look and do fixes", "it should be red for highlight and more of gold incorporated"):**
  - **Red:** every progress and recording bar (Tonight, the game card, Up next's playing row, the week chart's today, the live pill), with a gold tip on the Tonight and card bars. Rewind's peak hour joins the other standouts.
  - **Gold is the second accent:**
    - the Tonight timer digits;
    - a solid gold fill on selected nav tabs and segments;
    - a short gold underline under panel titles;
    - a gold foil edge on the Year month card;
    - Rewind kickers and cover glows;
    - Settings nav icons.
  - **Green** is left for the ground, the garland and small "now" marks (Recording dot, Playing now, Today line).
  - **Review fix:** the Year Collection summary's own frame cut through its label.
- **Shared fix:** the new goals panel's `.tn-goal` rule had the same name as This week's goal stepper and stacked "Goal − 14h +" into a column in every theme. It is now `section.tn-goal`.
- **Polish round** (Nenad: "do polish round"), mostly Rewind:
  - **Big numbers:** one red gradient for standout numbers (hours, #1, biggest night, 22:00, moments, achievements, titles) and one gold gradient for secondary ones (records, tiles, title figures).
  - **"Where you played" pie:** snow and pine slices with pine dividers inside a double gold ring. The top device is outlined in red.
  - **"Your shelf":** cells are 4px with a gold line. Empty cells are quiet. The lit cell gets the double gold line.
  - **Rhythm and biggest night:** non-peak bars are snow and the peak is red. Timeline chips are 4px: red for the standout, snow for the rest.
  - **Phone Rewind:** the garland keeps only its top swag, because the side runs covered text.
  - **High contrast:** checked with the new gold (gold text 11.9:1, gold fill ink 11.6:1, red 6.2:1).

## Round 87: review and polish of all five themes (2026-11-09)

Nenad: "i think 5 is enough, do review polish of all of them". Coffee is dropped, and its draft never reached a commit. Each theme had a review against `themes/CHECKLIST.md` on every screen, desktop, phone, TV and high contrast, with before and after shots.

- **Night (shared CSS):**
  - the top genre card on Year › Taste had dark text on its tint (now `--c-text`);
  - "Hours by month" had two amber standouts (the current month is violet on desktop);
  - moths were clipped at the canvas edge beside the live cover (`fx/flight.ts` keeps them 10px inside);
  - Rewind's "15 Aug" lost its descender.
- **Void:**
  - Rewind numbers share one silver gradient, with standouts in red;
  - the pie is ringed with the top slice outlined;
  - the shelf is quiet and square;
  - every leftover rounded surface is now square (Settings, the bell popover, search, toasts, TV, first run);
  - first run is black again, not grey;
  - the off switch has a visible ring;
  - Year's shortest session step reaches 3:1.
- **Arctic:**
  - one navy-to-mint gradient for Rewind numbers;
  - an ice pie with a violet edge and the lit slice outlined;
  - quiet shelf cells;
  - one violet standout instead of cobalt and violet split;
  - uniform kickers;
  - a rose notification badge, so it no longer shares "live" blue;
  - the switch's off track at 3.4:1 or better.
- **Sweetheart:**
  - one berry gradient for Rewind numbers (the old one faded into the ground);
  - a pie with a raspberry ring;
  - quiet pill shelf cells;
  - pink pill timeline chips replace Night's charcoal;
  - Rewind's rising hearts keep to the outer tenth of the screen (a twentieth on phone), off the text;
  - the TV card's hearts stay off "Back".
- **Christmas:**
  - the "Needs you" count and the card's "Left for you" are red;
  - the card tabs are gold when selected;
  - the profile picture uses Christmas's gradient;
  - the new goals panel and Up next goal flag are styled. The fixtures have no goal yet, so they are unseen on screen.
- **Shared fixes:**
  - "60%" on the Titles slide no longer wraps;
  - big dates keep their descenders;
  - very short timeline sessions are at least 14px and hide their label when narrower than 64px;
  - an empty shelf cell is never lit. That was a moth-core fix in `rewind_view/shelf.rs`, with a test.
- **Then (Nenad: "void effect in rewind is still in square shape it doesnt follow object", "logo moth when opening … sweetheart … and arctic, there is void disk as well, those should be removed"):**
  - **Horizon on text:** on big numbers and dates, which have no box, the specks spiralled along the text's invisible rectangle. They now orbit an ellipse round it (`fx/Horizon.tsx`).
  - **Splash ring:** Void's tilted ring had been copied into Arctic, Sweetheart and Christmas by `new-theme.mjs`. It is removed from all three, which now show the default glow in their own colour. On phones Void's ring is smaller, so it no longer runs off the screen.
  - The checklist now says to delete Void's identity rules after running the script.

## Round 88: second review-and-polish round, all five themes (2026-11-10)

Nenad: "review again everything and do rounds of polish". Each theme was reviewed against a fixed screen list. Afterwards one sweep compared all five on the goals panel, card, Taste, high contrast, Display, the bell, first run, the splash and the share card. The Tonight fixture now has goals (merge-main 271aa879), so the goals panel was seen in every theme for the first time.

- **Shared:**
  - **Card Goal row:** the empty row on the game card stacked into a centred column in every theme. It now sits like the Slot row, with its hint on its own line (`card.css`).
  - **Goals race bar:** its caption sits clear of the finish flag (`.tn-race` gap).
  - **Dev high contrast:** high contrast can now be turned on with `&hc=1` (`fixtureSettings.ts`).
- **Void:**
  - every leftover rounded surface is square, through the `--radius-*` tokens;
  - Year's "Hours by month" has one red, with the current month in silver;
  - the goal bar is silver, with red only on the flag;
  - first run no longer shows Steam cyan and GOG purple, and its cards are square;
  - the phone's Needs-you count is silver;
  - the late goal figure is lifted to 6:1.
- **Arctic:**
  - the rose badge wins on every badge;
  - status colours sit in three lightness tiers;
  - Year's "Hours by month" has one violet;
  - the session-length ramp is cool;
  - the top-genre share text is readable;
  - Rewind's cyan text is darkened to 4.9:1 on the aurora ground;
  - radius tokens added (no visual change).
- **Sweetheart:**
  - Up next and goal bars are pills;
  - the phone's goal rows no longer turn into pills;
  - the game card title has no muddy shadow;
  - the top genre tile has dark text;
  - the off switch is `#a9667f` (3.4:1 on the ground);
  - Rewind's hearts stay in the outer 6% (4.5% on phone).
- **Christmas:**
  - radius tokens added;
  - the phone's Up next lost a stray gold frame.
- **Checked, already right:** the splash in all five (the ring only in Void), the share card's looks, Display's theme cards and high contrast on Year.
- **Left as they are:** first run keeps the store brand colours in every theme but Void, which goes silver to stay monochrome. Steam, Epic and GOG keep their brand colours in Stores.
- **Card Goal row with a goal** (fixture from merge-main 050e8ee6): checked in all five themes. Christmas's goal bar is red with a gold tip on a pine track; Void's is silver with a red flag. The late box and slot buttons are square in Void and 4–6px in Christmas.

## Round 89: third polish round, phone and TV in all five themes (2026-11-10)

This round covered the screens the first two rounds checked least: phone Library list, phone card (with the new Goal row), phone Year, phone You, and TV Tonight, Library and Year, in all five themes side by side.

- **TV filter chips** (`.pad-day`, `tv-pickers.css`) ignored each theme's corners. They now take `min(16 × tv-u, --radius-tv-btn)`, so Void is square, Christmas has 4px corners, and Night and Sweetheart are unchanged.
- **Christmas:** the "lit by play" ring on recently played covers was a bright gold on every cover in a TV shelf. `--cover-glow` is now a muted gold (`#9c8048`).
- **Checked, already right:** everything else on phone and TV in all five themes. An earlier phone list shot without Christmas covers was only covers still loading.

## Round 90: polish round 4, dialogs, interaction states, empty states (2026-11-11)

Nenad: "continue and after that do 3 rounds of polish". This round went by area rather than by theme, with all five themes side by side for each screen.

- **Dialogs and sheets:**
  - `.dialog` now uses `--radius-dialog`: Void dialogs had been rounded.
  - Card popovers (`.cd-pop`, `.cd-pop-row`) follow the radius tokens.
  - Phone bottom sheets take their top corners from `--radius-dialog` instead of a fixed 20px.
  - Christmas dialogs get the greeting-card double gold line.
- **Interaction states:**
  - Text selection is a soft wash of the text colour in every theme. Night and Void had been selecting in their primary colour; Void's was red.
  - Hover feedback added where there was none or it couldn't be seen: nav tabs, the card's slot buttons (with a 1px press), Settings rows, Library chips and Tonight's week bars.
  - Keyboard focus is visible on the first 32 tab stops of Tonight, Library, Year and Settings in all five themes.
- **Empty and edge states:**
  - Christmas has its own empty-state mark: a red bauble with a gold cap.
  - On phones, the disabled "Your … Rewind arrives on …" line in Year was drawn as a button in four themes. It is plain text again.
  - Banners (update ready, sync strip, repair), long names, a 200-game library and locked theme cards were checked and are fine.

## Round 91: polish round 5, the rest of the dialogs, sparse data, effects (2026-11-11)

- **Dialogs and controls:**
  - The card's status menu was hidden behind the "…" button, because `.cd-head` isolates its stacking. The head now rises while a popover is open.
  - Log time's length buttons took a pale colour from `.dg-length span`, which was unreadable on Christmas's gold.
  - The search placeholder ends in an ellipsis instead of clipping.
  - On phones the switch kept its desktop box behind the track in four themes.
  - Void's and Christmas's switches now read clearly on and off: off ring 3.3:1 and 3.8:1, knob 4:1 on Christmas red.
  - Sync status, the TV controller map, the TV card, Log time and search, and the phone sheets were checked and are fine.
- **Sparse data:**
  - On phones the empty Library's HowLongToBeat note sat behind the dock. It now sits in the panel.
  - A month with a single bar drew as a full-width slab: an oval in Sweetheart, a block in Christmas. Bars are capped at 56px.
  - In high contrast the disabled Rewind caption is lifted.
  - Thin Year and Rewind, expired and ending licences and Settings' send scenes were checked and are fine.
- **Effects:**
  - Christmas's Rewind garland starts below the header.
  - Christmas's Rewind slides start below the swag (`--rwa-top` and `.rw-slide` top padding), so no label sits under the bulbs on desktop or phone.
  - Arctic's Rewind frost reaches less far (15% of the short side, at most 130px; 11% on phones), so the left-edge text stays clear.
  - The moths, horizon and hearts around small buttons stay within 14px. They had drifted onto first run's "Your library stays on this device".
  - Every effect runs at 60 fps on a 1920×1080 Rewind and stays still under reduced motion.

## Round 92: polish round 6, first run, a design critique, the phone (2026-11-11)

- **First run:**
  - Epic's pale brand colour vanished on Arctic and Sweetheart. It is now a dark ink there (`--brand` on `.fr-store`, `.fr-source` and `.fr-sp`; `Lighting.tsx` adds `data-store` to `.fr-sp`).
  - The lighting step's heading and footer get a soft wash so they read over the covers. The phone lighting step no longer scrolls sideways.
  - First run's switches went back to 44×26: a shared 40px button minimum had made them huge blocks.
  - Christmas's progress dashes and its big "1,250" are red.
- **Design critique:**
  - Christmas's theme card in Settings › Display was a copy of Void's swatch. It is now pine, gold and red.
  - Arctic's week chart lets today's cobalt bar stand out: the other days are pale cyan.
  - Christmas's Rewind numbers end in deep cranberry instead of pale pink.
  - Void's and Christmas's "Where you played" pie is dimmer, so the red figure stays the standout.
- **Phone:**
  - Settings › Stores' key field had been squeezed into a 186px column by a leftover margin. It is full width again.
  - The nested "Phone games" section in Tracking drew a second frame; the inner frame is gone.
  - The Year card's two buttons fit on one line in Arctic and Sweetheart.
  - Bottom tabs and rows show a tint while pressed.
  - Every phone button is 40px in all five themes.
- **For Nenad to decide:**
  - Store bars use the stores' own colours in every theme; Void could go silver.
  - The five theme cards wrap 4 + 1 in Settings › Display.
  - Night's and Sweetheart's opening stat strip uses three colours, where the other themes use one.

### Round 93: Nenad's three answers

- **Store colours:** they stay the stores' own colours in every theme, Void included.
- **Theme cards:** Settings › Display shows at most three cards in a row, so the five themes sit 3 + 2 rather than 4 + 1. Phone keeps two per row.
- **Rewind's opening strip:** Night keeps its four colours from the v20 design. Sweetheart now uses one deep rose like the other themes. On phone, an odd last stat spans the full row instead of sitting alone at half width.

### Round 94: polish and performance

- **TV Rewind:**
  - The opening number used `vh` sizes that ignore TV's 1.5× zoom, so it grew to about 570px and pushed "hours of play" under the stats. On TV it is now capped at `28vh / --ui-zoom`, and the content starts below the header.
  - The #1 badge on "Your number one" sat at a fixed 96px, over the progress caption. It now follows `--rwa-top`, so it clears the TV header and Christmas's garland.
  - Christmas on TV starts its content below the garland, with a smaller opening number and a shorter stats strip, so everything fits.
- **Void game card:** the main action button takes the full row on desktop, as in the other themes, so "…" no longer wraps alone.
- **Performance** (busy CPU on a 4× slowed CPU, measured with `scripts/perf/bench.js` on `?theme=`):
  - Horizon (Void) draws its three rim strokes once into a cached layer and fades that layer. Trails are drawn in three bands instead of one stroke per segment, and `edgeAt` no longer allocates closures. Void's game card went from 882 to 442 ms/s and Tonight from 581 to 276 ms/s.
  - Frost (Arctic) upscales its bloom with low smoothing (it is a blur anyway) and repaints the sheen every other frame. Tonight went from 846 to 556 ms/s.
  - Lights (Christmas) redraws the full-screen Rewind frame at 30 fps. The garland sways slowly, so it looks the same. Rewind went from 48 to 59 fps.
  - `bench.js` dismisses the "Decide later" prompt and finds the Rewind button by its current name, so the Rewind and Year-tab scenes run again.
- High contrast in all five themes passed AA on every text node of Tonight, Year, Settings and the game card.

### Round 95: unslop audit (polish mode)

The unslop audit covered Tonight, Library, Year, Settings, the game card and phone. The copy is clean: no exclamation marks, emoji, hype words or wordy placeholders. The design is light on slop, so only alignment problems were fixed:
- **Settings nav:** Phosphor glyphs are 17–19px wide, so the labels started 1–2px apart. Icons now sit in a 20px box (30 TV units on TV), and every label starts on one line. The card's "…" menu rows and the search palette rows get the same fixed icon box.
- **Tonight:** "Beat it before it's out" was the only centred panel title. The goal panel's header now stretches, so the title sits left like every other panel, while the goal body stays centred.
- **Game card:** the "Open in Tonight's goals" link was indented 13px by its ghost-button padding. It now lines up with the Goal label.
- **Suggestions, not changed (they come from the v20 design):**
  - Year › At a glance draws four gradient numbers in three colours. Phone already shows them in one colour.
  - The card's three stats use three hues.
  - Form labels and `.tag` are uppercase and tracked (`moth-night.css`).

### Performance reviews, part 2 (2026-12-02)

Memory, phone, Effects tiers and bundle; headless Chromium, CPU at 4x.
- **Memory.** No leaks in any theme. Plan idle for 90 s and the recap for 90 s hold steady; DOM nodes and listeners settle after the first card opens (a one-time cache). The heap still grows about 10 KB per card open on the production build, and a heap-snapshot diff puts all of it in V8's compiled code, not app objects.
- **Phone (412x915).** Nothing phone-only: idle and scroll costs follow desktop. Reef draws one small canvas (388x424) on the phone; the rest is headless software compositing.
- **Effects tiers.** Lite and Reduce motion cut Plan idle to about 60 ms/s main thread in every theme. Balanced saves little outside Sweetheart, Polar (fps 21 to 39) and CRT, as designed (it halves particle counts). Two themes ignored Reduce motion, both fixed in moth-themes: **Cassette** (VU meter, play key, week bars and grid kept moving; its still look was tied to the system setting and lost to id-weighted rules, 393 to 60 ms/s; the app setting and the system setting now give the same still picture, pixel-identical) and **CRT** (the flicker stop for Balanced, Lite and Reduce named `html::after`, but the flicker is on `body::after`). Cassette Lite also stops today's week bar, as its rule intended.
- **Bundle.** The startup chunk `core` is 476 KB, 186 KB of it theme effects. Loading each theme's effect on demand cut it to 332 KB but startup did not move (the same within noise at 4x: V8 only pre-parses code it does not run), so it stays one chunk. The Phosphor icon CSS (3,060 classes) costs about 10 ms at 4x; icon names are free strings, so trimming it could blank an icon.

### Performance reviews (2026-12-01)

Headless Chromium, the `VITE_BENCH=1` production build (fixtures and every pack), CPU at 1x and 4x.
- **Idle and recap.** The costs are the theme canvases (Polar's aurora, Reef's card and fish) and, in headless only, software compositing. Off-screen, hidden and zero-size canvases already draw nothing. Arctic's bar snow moves by `background-position` and repaints the page (about 11% of the main thread on Plan); moving it to a transform layer would put the snow over the crust, so it is a proposal, not done.
- **Interactions.** At 1x every tab switch, card open and Settings step stays under 50 ms on Night. Opening Plan in a theme costs one 130-320 ms frame: the first layout and the effects' first frame. **Reef** drew its whole reef (rock, stone frame, corals) again on every visit; the art is seeded and depends only on size, so it is now shared by size (`artFor` in `fx/Reef.tsx`): Plan's first frame 317 to about 190 ms, pixel-identical. The silhouette card's moving light is clipped to the back and front halves it already has (the same outline, alpha within 2/255 on edge pixels) instead of a third full reef, the two halves are drawn in one pass (`drawReefHalves`, byte-identical), and the merged colour image the silhouette card never shows is no longer built at 30 fps. Opening Plan 317 to 150 ms; cold start's longest task 1.7 s to 1.2 s at 4x.
- **Startup.** Night shows content at about 0.8 s and its main view at 1.9 s (4x); themes add about 0.5 s of first effect frames and layout. The splash leaves at about 4.6 s in every theme.

### Scroll round 4 (2026-12-01)

- **Entry animations no longer hold their end.** Screens (`mScreen`), Stats panels (`mPanel`) and the Stats month columns and cards (`yp-rise`) fill `backwards` instead of `both`, with `isolation: isolate` so their stacking context stays. A finished `both` fill kept a transform animation on dozens of elements for the life of the screen, and the compositor carried them all while scrolling. Pixel-identical with animations frozen. Headless, 4x throttle: Reef Stats 48 to 53 fps, Polar Stats 49 to 55, Void Stats 53 to 57.
- **Coffee Library** draws its games-panel seam as a dashed border on `::after` (moth-themes) instead of an outline; same pixels, 47-51 to 56 fps.
- **Left as they are.** Cassette Plan (the notes and player are the cost; both are protected) and CRT Stats (nothing on the page moves the number in headless software compositing).

### Scrolling and round 3 (2026-12-01)

Nenad: the newer themes jitter when scrolling with the mouse wheel.

- **Effects hold while you scroll.** Every effect canvas runs through `fx/loop.ts`; while a wheel, scroll or touch move is under way it keeps its last frame and picks up again 150 ms (`SCROLL_HOLD_MS`) after the last step, then draws at 30 fps for the rest of the input window. Headless, 4x CPU throttle, wheel up and down: Polar 29-33 to 54-55 fps on Plan, Library and Stats, Reef Plan 37 to 55, Reef Library 42 to 54, Arctic and Void Plan 51-52 to 55-57.
- **Reef's sea life** (grass, soft corals, anemone, fan) is inked on its own layer at 30 fps instead of every frame; main thread on Reef screens down 13-23%.
- **Cassette's light sweep** moves by transform instead of `left` (same path), so it no longer lays out the player every frame (Plan scroll 42 to 49 fps throttled).
- **Polar** header date and Library game count sit in small night pills of their own size; **Sweetheart** hearts vanish within about two frames on recap text.
- **The installed app renders on the Intel iGPU.** The Nix wrapper puts the package's Mesa EGL first (`flake.nix`), so on the dev laptop (Intel UHD TGL GT1 plus NVIDIA, external monitor on the NVIDIA HDMI) WebKitGTK renders on the weakest GPU and every frame crosses to the NVIDIA output. Not changed here; a packaging question for Moth Main.

### Theme loop rounds 1 and 2 (2026-12-01)

Nenad asked for a Deals check in every theme and the optimization loop ("apply fixes, run next loop").

- **Deals badge.** The discount badge fades from `--c-highlight` to `--deal-cut-to` (default `--c-violet`) with ink `--deal-cut-ink` (default `--c-highlight-ink`). Cassette's badge ends on its light teal and Reef's ink is white; every theme now reads 4.7:1 or better at both ends.
- **Recap timeline.** A session block too narrow for its time drops the duration first ("21:45 to 23:30"); the full "{} to {} · {}" stays as the block's title. The cutoff is a 170px inner width, so "20:30 to 22:58 · 2.5h" still shows whole.
- **Frost.** While the card frost grows, its frozen layer rebuilds at 30 Hz, not every frame (offscreen rebuilds 340 to 206 a second on the recap cover); the look is the same.
- **Sweetheart hearts** fade off recap text faster and keep a wider gap.
- **Speed.** In headless software rendering Polar's recap (about 20 fps) and Reef's Stats (about 40 fps) are slow because of compositing moving full-screen layers, not script; the main thread is mostly idle. They are left as they are until measured on real hardware with the frame meter.

### Themes as collection cards (2026-11-27)

Nenad found eleven theme cards crowded in Settings, with more themes coming. Mockups compared on the real Settings page: colour chips, a large preview over a sideways strip, a one-line row with a full-screen gallery, chips plus gallery, a whole-app try-on (dropped: switching is already instant), and collection cards. He chose collection cards in one scrolling line ("Make it line, you can scroll"), with the game card effect shown whole.

- `scripts/theme-cards.mjs` replaces `theme-stills.mjs` and `theme-loops.mjs`: it hides everything on Plan but the game card, then records a 280x380 still and a short loop of the card with 44px round it, so frost, lights, beans and rings are never cut. All eleven: about 1.7 MB.
- `ThemeDeck.tsx` replaces the card grid: one line, same height for any number of themes, wheel scrolls it sideways, arrows at the ends, opens on the theme in use, picks at once. Name, description and licence line of the card under the pointer (else the theme in use) sit under the line.

### Round 108: theme cards play their recording card (2026-11-14)

Nenad approved the theme card mock ("i like the theme card mockup", https://claude.ai/artifact/WcU7e6expvJ6ovnSo7VpAE v4) and asked that every card preview how its theme looks while a game records, locked themes included.

- **Loops:** `scripts/theme-loops.mjs` records about three seconds of each theme's recording card (the Tonight card while a game records, with the game renamed as in the stills) into `app/src/themes/loops/<id>.webp`, 380x160 at 12 frames a second, about 870 KB for all five. Paid themes load from a sibling `../moth-themes` checkout, so the script fails loudly when one is missing. Loops and stills stay in the public app (Nenad, 2026-11-14), so a locked card plays without its pack.
- **Cards (`ThemePreview.tsx`):** the still shows first; the loop plays over it for the theme in use, and for another card while the pointer or keyboard focus is on it. Nothing plays under reduced motion (system setting or Moth's own). Test: "play the theme in use, and another while the pointer or focus is on it, and none under reduced motion".
- **Not built yet, waits for the feature API:** "Redeem code", "Get it", "Renew", the downloading and waiting states and the Supporter code row. They need per-card pack status, `redeemCode` and `retryPackDownload` in the generated bindings (asked of backlogapp-76 for the feature builder).

### Round 107: fresh review of the pace slider and the goal panel (2026-11-14)

Audit: 74 scenes at desktop and phone, clean after one audit fix (a hit area widened with an absolutely placed `::before`/`::after` now counts at its widened size; the panel grip is exempt, see `scripts/visual/README.md`). Fresh reviewer: 25 findings plus notes.

**Fixed**
- Goal setter on phone: the How far control ran past the panel at 360 and 320 wide. The setter now stacks its rows and its segmented controls fit the width under 719px.
- Pace slider: the mark ticks sat up to 8px left of the thumb (the thumb's centre travels from 11px to width minus 11px). Ticks use the same travel and sit under the thumb, 2px wide, below its rim; "20h" is centred on its point; the Firefox thumb is 22px like the others; both marks have a key dot; a pressed mark keeps weight 500 so it does not push its neighbour.
- The goal panel offered an amber "Play now" for the game being recorded. That game now shows "Recording"; with another game live the button is secondary.
- Desktop You page: rows inside a group drew their own rounded ring, so every joint had two corners and a double line. Group rows are flat with a hairline at all sizes; the page is at most 720px wide.
- Settings › Devices rows ended 24px short of the section's right edge (`.ss-device` width).
- Game card stats truncated "Yesterday" on desktop; the three stats now size to their content.
- Year › Records: a tile whose sub line wraps sat 8px higher than its neighbours (centred content); tiles now start at the top.
- One name for the weekly hours on Tonight: This week's stepper says "Hours a week" like the Plan slider ("Goal" now only means a finish-by goal). Texts "Weekly goal", "Lower weekly goal", "Raise weekly goal" retired from every ui catalogue. Settings' Rust row still says "Weekly goal": features side.
- Goal setter: "A date | Before a release" no longer stretches the row (also on the game card); the setter's cover matches the goal panel's (44px, 2:3, hairline); the empty goal panel centres its text and button in the row's height; "Done" in the goal setup is secondary (it only closes an editor that saves each change).
- Spacing on the 4px scale in the goal panel and the Plan box (gaps 18 to 16, 14 to 12, 3 to 4, 10 to 12; Plan box 12px inset, marks 12px below the ends).
- Steam row: the refresh icon button and store actions are the small size, so the row lines up. Library header chip is 32px on desktop (40px stays on phone). Sync status back link is the same ghost button as Settings' other back links.

**Features side (reported, not mine):** first run on phone points at "You → Add a phone" (copy.rs:57; the control is Settings › Devices › Pair a device); the goal tile "28 / until the date" has no unit; "Linux · this device" next to a "This device" chip.

**Kept for a later round:** "13 things need you" against "13 decisions" (needs new plural texts), "about 25 min a day" inside its tile, Hide dialog button stacking on phone, sync folder-missing notice tone, Needs you popover fade, Help row button labels, decision chip indent, disabled primary glow; seven audit scenes that repeat another scene, and audit scenes for the open Plan control and the goal setter.

### Round 106: a new panel keeps its place in a saved layout (2026-11-14)

Nenad: "what happened with the beat until released panel?" It was at the bottom of Tonight.

- **Cause:** a tab's saved order lists panel ids, and a panel not in the list was ordered last. "Beat it before it's out" used to exist only once a goal was set, so for anyone who had rearranged Tonight without ever having a goal, the now always-present panel went under Last 7 nights. The dev fixture has no saved layout, so the round that built it never saw this.
- **Fix (`PanelGrid` `order`):** saved places are spaced a hundred apart, and a panel the saved order does not know sits just after the nearest panel before it in the page's own order (or first, when none is known). Nothing is rewritten in the saved layout; moving any panel saves the order as shown, which then includes it.
- Test: "a panel that is new to a saved order takes its usual place beside its neighbour, not the end". Checked in the browser with a saved Tonight order that lacks the goals panel: it shows first, where it is by default.

### Round 105: Latvian and Estonian (2026-11-14)

Nenad: "Add latvian and estonian". Moth now has 27 languages.

- **Language table:** `Lang::Latvian` (`lv`, "Latviešu") and `Lang::Estonian` (`et`, "Eesti") in `i18n/mod.rs`, with their three catalogues each (`catalogues/`, `ui/`, `views/`), and both codes in the backend's allowed `language` values.
- **Plurals:** Latvian has zero/one/other (`plural.rs`), so every counted text has `|zero`, `|one` and `|other` ("10 dienu", "21 diena", "3 dienas"). Estonian uses one/other like German.
- **Numbers and dates:** both use a narrow no-break space for thousands, a decimal comma, and day before month with a point ("5. nov").
- **Texts:** about 3,300 per language, machine-drafted from the English keys in batches with one glossary per language (Tonight = Šovakar / Täna õhtul, Up next = Nākamās / Järgmisena, Rewind = Atskats / Tagasivaade). Every text keeps its slots, edge spaces and end punctuation (`scripts/check_catalogue.mjs`, the core's catalogue test).
- **Fonts:** all Latvian and Estonian letters are in the three bundled faces' Latin Extended subsets; nothing new is loaded. Checked on Tonight and Year in the dev fixture.
- **Fixed on the way:** German "by" in a goal's "Finish my run by 24 Oct" said "von" (now "bis"), and "out 18 Mar" for a coming release said "erschienen" (now "erscheint").
- **A chapter title read a game's name as a number.** "The {} month" and "The {} year" take the top game ("The Silksong month"), but ten languages had an ordinal ("Der {}. Monat", "Le {}e mois", "{}月"). Now de, fr, it, nl, pt, ja, ko, zh, et and lv name the game ("Der {}-Monat", "Le mois {}", "{}の月", "Kuu: {}").
- Settings was checked in Latvian too (every row of Display is translated).
- Dev fixtures stay at six tracked languages; `MOTH_ALL_LANG_FIXTURES=1` writes the rest, including `lv` and `et`, for a local look.

### Round 104: goals are set on Tonight (2026-11-14)

Nenad: "it should be a card in tonight and you should be able to set it from there as well" ("yes, build it").

- **"Beat it before it's out" is always on Tonight.** With no goals it says what a goal is and has "Set a goal"; before, the panel only appeared once a goal existed, and a goal could only be set on a game's card or from a wishlist row in Coming up.
- **Set a goal:** the game picker (Up next first, then the library; `GoalPicker` with no release) and then the goal's choices inside the panel (`GoalSet.tsx`): Finish by a date or before a release, How, How far, Done. They are the card's own pieces (`GoalSetup` in `card/GoalRow.tsx`, `FinishBy` in `card/PlanSection.tsx`), so both places stay the same; `GoalSet` loads the game's card for its plan section and saves through the same calls, each with Undo.
- **A game outside Up next** has no plan, so it has no finish date to race: the panel says so and offers "Add to Up next", then shows the choices.
- **With goals:** "Add a goal" sits in the panel's head. "Change goal" now edits in the panel (it opened the card); the cover and the other goals' rows still open the card.
- **Fix found on the way:** a press inside a dialog opened from a panel could start a panel resize. React sends a portal's pointer events to the grid, and the grid only looked at where the pointer was, so a picker row lying over a panel's edge was captured and the click never arrived (Coming up's picker had the same fault). The grid now ignores presses whose target is outside it (`PanelGrid` `edge`).
- **Dev fixture:** Tonight's goals and the library's cards are separate fixtures, so a goal set here does not appear in the fixture's goal list, and Silksong's Change goal shows an empty date. The app reads both from the same prefs.
- **Texts:** six new ui keys in all 24 catalogues.

### Round 103: dev fixture for the "Before a release" reel (2026-11-14)

- **Picking a release on a card now shows in the dev fixture.** With `?cardScene=release-pick`, choosing Slay the Spire 2 under Goal › Finish by › Before a release swaps in the plan of the generated card that has that release chosen (today, done and release track), and Clear brings the choices back. Before, the fixture saved nothing and the card stayed on the list. Test: "a release picked as the goal shows on the card, and clearing it brings the choices back".
- **Slay the Spire 2 has its own Steam id in the fixture** (2868840). The old id belonged to another game, so its cover was wrong.

### Round 102: the pace slider in Up next (2026-11-13)

Nenad approved the mock ("Yeah its good") with the range raised to 80h ("streamers do more then 40h").

- **Where:** Up next's Plan control, above Games at once. The − / + on This week stays; both set the same number (`prefs.hours_per_week`).
- **Scale:** the first half of the track runs from the lowest pace to 20h, the second half from 20h to the top, so everyday paces keep one hour per step of travel and full-time play still fits (`paceScale.ts`). The ends come from the plan (`min_hours`, `max_hours`), so the slider follows the core's limit.
- **Live preview:** while the slider moves, Up next shows the plan `previewPlan(hours, lanes)` returns: nothing is saved, one request is in flight at a time and only the newest pace is asked for (`usePacePreview.ts`). Letting go (the input's native `change`), a mark, or an arrow key's key-up saves once through `setGoalHours`. The draft belongs to the plan it started from, so the saved plan replaces it and a failed save falls back to the old plan.
- **Keys:** arrows move one hour anywhere on the track, Page Up / Page Down five.
- **Marks:** two buttons under the track, with a tick each at their place on it. "Your last 4 weeks · 9h" is `recent_hours` (whole hours over the last four full weeks, none before Moth has four weeks). "Every goal on time · 6h" is `on_time_hours` (the lowest whole pace at which no planned game misses its date, for the current games at once; none when nothing has a date or no pace in range works). A mark that is the current pace uses the shared selected style, not amber.
- **Core:** `PlanView` gained `min_hours`, `max_hours`, `recent_hours` and `on_time_hours` (`tonight_view/plan.rs`). The weekly limit is 2h to 80h everywhere (`onboarding::GOAL_MAX`, `tonight_view::GOAL_MAX_HOURS`): This week's stepper, Settings, first run's Evenings (its backend check now reads the core's limit instead of its own 2..=40) and merged prefs.
- **Backend:** `preview_plan(hours, lanes)` builds Tonight's input, swaps in the asked pace and games at once (both clamped) and returns the plan. It only reads; prefs, undo and toasts are untouched (test: `a_plan_preview_uses_the_asked_pace_and_lanes_and_saves_nothing`). The limit and the command sit in the main session's area; that session was not answering, so they were done here.
- **Dev fixture:** `fixture_scenes::write_plan_paces` writes the recording scene's plan, credits date and week note at every pace and every count of games at once to `fixtures/plan/paces.json`, so the fixture's Up next, playing card and This week follow the slider with the app's own maths (English, a game live). The recording scene's two goals now also carry their dates into the plan, as they do in the app, so their flags show; the sample history covers four weeks (9h a week) with a gap on 14 Sep so the streak is unchanged.
- **Texts:** "Hours a week", "Your last 4 weeks · {}" and "Every goal on time · {}" in all 24 ui catalogues.

### Round 101: Vietnamese body text in one face (2026-11-13)

- **Vietnamese body text sets whole words in Onest** (Nenad's yes, 2026-11-13). Instrument Sans lacks 47 Vietnamese letters (ờ, ệ, ữ ...), so those glyphs came from Onest in the middle of words set in Instrument Sans. `:root:lang(vi)` puts Onest first in `--font-body`; the share cards do the same through `fontBody()` in `rewind/share/draw.ts`. Headings (Unbounded) and mono (Geist Mono) already cover Vietnamese and are unchanged. Russian and Ukrainian body text was already all Onest, since Instrument Sans has no Cyrillic.
- Checked every character used in the 25 catalogues against the bundled fonts' unicode ranges: all Latin languages are fully covered by the three fonts; ja/ko/zh/ar/he use the bundled Noto faces.
- **Mock for approval:** Up next with the hours a week as a slider (dates, bars and the timeline's scale follow the drag). Not built.

### Round 100: dev fixture for the site recordings (2026-11-13)

- **A goal set on Silksong's card now shows.** The dev fixture kept only the date, so the card went back to "Set a goal". moth-core writes a second card, `cards/silksong-goal.json` (Finish my run by 24 Oct, on track), and the fixture shows its plan once a date is set and the plain plan again when it is cleared. English only; other languages keep their own card.
- **`?cover=<appid>~<url>`** (repeatable) gives one fixture game another cover, as a custom cover does in the app. The site recordings use it for Zenless Zone Zero (`local:zenless-zone-zero` and Rewind's `local:zzz`); no cover file is added to the repo.
- **The unmatched-program fixture paths** say `/home/mira/...`, matching the demo profile, instead of a real name.

- **Two fixture games had another game's Steam id**, so the dev fixture showed the wrong cover: Cocoon (now 1497440, was a screen recorder's id) and The Case of the Golden Idol (now 1677770). Every numeric id in the two fixture files was checked against the store's name.

### Round 99: pairing keeps its code (2026-11-13)

- **Pair a device from Settings jumped back to the two choices.** Found while taking product-page screenshots: "Show a code on this device" showed the code for a moment, then the dialog returned to "Show a code / Enter a code". Settings passes a new `onClose` on every render, which gave `PairFlow` a new `close`, a new `take`, and so re-ran the effect that opens the session with `choose`. `PairFlow` now keeps `onClose` and `onPaired` in a ref, so the session opens once per dialog. Test: "a parent that renders again with a new onClose keeps the code on screen and opens the session once".

### Round 98: theme cards show the real thing (2026-11-13)

- **Settings theme cards** show a still of Tonight's live card in each theme, with its effect (frost, fairy lights, glitter, Void's red light), instead of the abstract bars. Locked cards keep full colour, with a lock badge on the picture. Phones show one card per row so the picture stays legible. Nenad approved option A and dropped B, the live whole-app preview, because previewing a locked theme live would need its pack opened without a licence.
- `scripts/theme-stills.mjs` makes the stills: Moth's generated art, a made-up game, and no text except the name and clock. `app/src/themes/README.md` explains why.
- Asked backlogapp-76 to refuse saving a theme the licences don't cover, and to fall back to Night at start (backend; no-op while `PAID_THEMES` is empty).

## Round 97: theme key entry (2026-11-13)

- **Settings › Display, under the theme cards** (approved mock 34f830eb): a "Theme key" row with a text box (left-to-right in every language, since keys are Latin text) and **Add key**. Success shows Rust's message, clears the box, reloads Settings so paid cards unlock, and lists the held keys: kind, holder, and "Valid until {date}" or "Yours for good". A wrong key keeps the text, marks the box and shows Rust's reason until the text changes.
- **Support Moth** row with "Open the supporter page", only when `data.links` has the support link (never on Android, none while `SUPPORT_URL` is empty).
- **Paid theme cards' "Ends on {}" / "Expired on {}"** used an English short month; they now use `day_label`, which adds the year when it differs.
- Copy goes through `t()` with drafts in all 24 ui catalogues, including the Subscriber and Contributor kinds.
- **Phone recording card at 360px and below:** Stop and save and Pause drop their icons and keep the label on one line. Japanese was breaking mid-word ("停止して保 / 存").
- Checked with the new ja/ko/zh/hu/ar units: Tonight, Library, the card, Year and the log sheets are clean at desktop, phone 320 and TV. Big figures stay in the compact "28.5h" form in every language (`format::fh`).

## Round 96: Nenad's three unslop answers

Nenad asked for the three suggestions from round 95:
- **Year › At a glance:** numbers use the text colour and labels the muted colour in every theme, as on the phone, instead of each card's own tone. Christmas keeps red, its one data colour.
- **Game card stats:** only "Left for you" keeps the accent, because it is the planning number. Played and Done around use the text colour, and "late" keeps coral because it means something. Sweetheart's and Christmas's own overrides follow the same rule.
- **Capitals:** no CSS-uppercased label renders on any main screen; the lamp identity already turns them off. The only capitals were the Release radar's month tiles ("SEP"), uppercased in Rust (`tonight_view/week.rs`). They now read "Sep". The fixtures were regenerated and the mock updated.
- **Log a session:** the "Same as last time" shortcut's Save is now a secondary button, so "Log it" is the dialog's only primary action. TV already used a ghost button there.
- The unslop pass on overlays and every Rewind slide found nothing else. Search, the Needs you popover and Rewind (where the colour belongs) keep their look.

### Round 97: unslop on the Year tabs, Frost stars

- **Year › Collection:** the four summary numbers (added, started, finished, to the pile) arrived from Rust in four colours. They are now the text colour; Christmas keeps red. "New faces and old friends" shows its three shares in the text colour as well.
- **Year › Taste:** genre tiles were each tinted and outlined in their own colour, like a rainbow. They are now neutral surfaces with a hairline, and only the leading genre keeps the highlight. The taste tags are quiet neutral chips.
- **Charts keep their series colours,** because there the colour tells series apart.
- **Frost:** star glints pre-render their radial gradient into 16 tinted sprites, drawn with `globalAlpha`. Before, every frame built a fresh gradient for every star. The output is the same. Arctic's Tonight on a 4× slowed CPU went from 556 to 475 ms/s and the card from 567 to 479.
- **Checked, not changed:** Tonight seemed to re-render every second in a short profile. A 15-second settle shows it was the panels mounting.

### Round 98: Coming up

- **Empty line:** "Nothing wishlisted or announced yet." showed under the list even with three releases in it, because Rust always sends the line. The dialog now shows it only when the chosen filter has nothing in it.
- **Empty filters:** a filter with nothing in it (for example "DLC 0") is disabled instead of opening an empty list. Every filter is still there.
- **Release rows on narrow screens (under 560px):** the action button used to wrap onto its own centred line, so each row was about 175px tall. The row is now a grid: cover and date on the left, and the name, date line and button stacked beside them, with the icon aligned to the name. Rows are about 120px. This also covers the Release radar on a narrow desktop window.
- **A way into Coming up on the phone:** the phone's Tonight has no Release radar, so nothing opened Coming up there. When the Library is filtered to the wishlist and has games in it, a "See all upcoming" button now ends the active filter row ("Wishlist ×  Clear all"). This saves a row (Nenad's choice). On the phone the button drops its icon so the row fits at 390px. The words come from Rust (`LibraryTexts.coming_up`).
- **Saved views on the phone:** with a filter on, the chips row shrank to fit, so "Save view" was drawn over the last chip. The chips now keep their width and the row scrolls sideways as intended.

### Round 99: first run, Settings, review answers

- **First run › Where do you play?:** Epic's and GOG's "Use …" switch sat after the game count and pushed "Disconnect" onto a second line. It now sits in the card's top-right corner, opposite the logo, so all three cards end on the same "Found N games · Disconnect" line. The rows under "Anywhere else?" keep their layout.
- **First run › Your evenings:** Back was a separate link under the action row. It now sits at the left of the row (Back · Skip, use 8h · Continue), as on every other step. The unused `.fr-back-link` style is gone.
- **First run › Your first three:** the picks grid stretched to fill the screen, which left an empty band of about 130px between the picks and the plan line. The step is now vertically centred, and the plan line and buttons follow the picks.
- **TV Rewind opening number:** Christmas had its own smaller size (20vh), which broke the rule that themes never change font size. Every theme now uses 22vh / `--ui-zoom` on TV, down from 28vh. Christmas fits under its garland with 21px to spare, and Night's slide is less cramped.
- **Library:** the status mark on tiles and the header's quick-filter group shared the `.lb-quick` class, so the filter group picked up the mark's -4px margin and radius. The status mark is now `.lb-qs`, and Void's square-corner rule follows it.
- **Stores that aren't connected (Nenad's answer):** Settings › Stores showed "Stop refreshing" on Epic and GOG while they weren't connected. A store that isn't connected now just says "Not connected" and offers Connect. "Stop refreshing" appears once it is connected. The experimental PlayStation and Nintendo connectors follow the same rule (`unofficial.rs`).

### Round 100: frontend texts ready for translation (localisation phase 4)

- **`t()` and `tp()`** (`app/src/i18n/`, see its README): every English text written in a component now goes through `t("…")`, or `tp(n, one, other)` when it changes with a count. That covers about 1,400 calls in about 220 files, giving 886 keys. With no translation the English text shows, so English screens are unchanged.
- **Keys:** `moth-core/src/i18n/ui_keys.json` lists every key and is generated by `app/src/i18n/keys.test.ts`. A test fails when a key is missing from the list, or when a call uses a variable instead of a literal. Translations go in `catalogues/ui/<code>.json`, apart from the Rust catalogues.
- **Moved to Rust:** Up next's "Everything done by … at …h a week, N games side by side" line is now `PlanView.done_line`. It used to be built in TS with its own hour formatting.
- **Selectors no longer depend on words:** the D-pad found Up next and the time chips by their English aria-label, which would break in any other language. They now use `data-section="up-next"` and the `.tn-time-chips` class.
- **Constants:** module-level English tables (nav, tabs, status rows, share labels and others) became functions, so they are translated at render time.
- **Layout checks in dev:** `?lang=long` stretches every text written in a component by about 40% and adds accents. `?dir=rtl` flips the page. At 1440 and 390 wide, Tonight, Library, Settings and Year hold with the long texts.
- **Machine-drafted translations for all 19 languages** are in `moth-core/src/i18n/catalogues/ui/<code>.json`, about 880 to 910 entries each, with every plural form the language has. Nenad accepted machine drafts for now. A native speaker reads them before release.
- **Trying a language in dev:** add `?lang=de` (any code) to the address. The fixture then loads that language's catalogue. Text built in Rust stays English until backlogapp-76's Rust catalogues are filled.
- **Layout fixes from the check:** Tonight's "Stop and save" wrapped onto two lines on the phone in German, French and Russian. Those languages now use a single verb ("Beenden", "Terminer", "Завершить"). The Russian and Ukrainian page title "Tonight" was cut off on the phone, so it's now just "Сегодня" / "Сьогодні". The Year card's Rewinds button wraps to its own line in German, Polish and Dutch. It wraps cleanly, so it stays.
- **Dates and numbers in TS:** `num()` and `dateIn()` (`Intl.NumberFormat` and `Intl.DateTimeFormat` for the chosen language) replace the hard-coded `"en-GB"` calls in Rewind and the hand-built day and month order in `pad/dates.ts` and the TV clock. English keeps its own short forms. Clocks stay 24-hour (agreed with backlogapp-76, so there is one formatter on each side).
- **Whole sentences instead of joined words:** Year's "Previous {} / Next {} / Where the {} went", which filled in "year" or "month", is now a separate whole sentence for each, so translators never inflect a lone word. "Started at on {}" is fixed to "Start time on {}".
- **Fonts for other scripts (Nenad: "do it"):** Unbounded, Instrument Sans and Geist Mono have no Japanese, Korean or Chinese characters, and Instrument Sans has no Cyrillic. Bundled fallbacks now sit behind them in every stack: Onest for Cyrillic body text, and Noto Sans JP, KR and SC for CJK. Latin text keeps the same fonts, and themes still never change fonts. `<html lang>` follows the language, so Chinese and Korean put their own Noto first (Han characters are drawn differently in each). The fonts come in unicode-range slices (about 14 MB on disk, of which a screen loads only the slices it uses). The share card's canvas uses the same fallbacks.
- **Right-to-left check (`?dir=rtl`):** the layout mostly mirrors by itself (flex and grid). Two things didn't. Up next's timeline drew its bars, ticks, today mark and flags from the left. They now use `inset-inline-start` and logical margins, borders and alignment, so the timeline runs right to left. On the phone, Up next's header buttons sat on top of the title; they now use `inset-inline-end`. A full RTL pass waits until Arabic or Hebrew is added: about 400 physical left/right rules in CSS and about 60 inline styles in components, plus direction arrows that should flip.
- **Review of the t() change (two fresh reviewers):** no English changed and no behaviour changed. No `t()` runs at module load, and the renames of variables called `t` are complete. Two leftovers were wrapped: the bulk bar's "Selection actions" / "{} selected" and the panel grip's move and resize hints. Translated into all 19 languages.
- **Long-language layout pass (de, fi, ru, ja):** two things broke. On the phone, the Russian Library title was cut off next to the live-session pill; the pill's inner padding is now 7/8px instead of 10/12px (`phone.css`, `.m-hdr .m-live-pill-main`), and English looks the same. The bell's "Use the suggested days" button ran to three lines; it now has shorter translations in de, fi, ru and ja.
- **Error matched by its text:** the cover search recognised "picture gone" by its English message. backlogapp-76 is adding a `picture_gone` error code, and until then that message stays untranslated.
- **25 languages (Nenad):** Arabic, Hebrew, Indonesian, Vietnamese and Hungarian are added. Noto Sans Arabic and Noto Sans Hebrew are bundled fallbacks like the CJK ones (about 1.3 MB). Their catalogues and the full RTL pass follow.
- **Still to do:** the Rust-built copy, which is most of the English still on screen, split between backlogapp-76 and this branch. Then the full RTL pass, and a layout check with everything translated.

### Round 101: the whole app localised (25 languages), full RTL pass

- **Rust-built copy for my screens:** Tonight (and its plan, picks and Coming up), the game card, Year (every tab), Rewind and its share copy, title badges, the playstyle card and the placement questions all go through `tr`, `tr_with` or `tr_plural`, and their text is now whole sentences. Rich sentences with mono numbers use a `rich()` helper that translates the whole sentence and then fills its slots. Dates use the shared `i18n::day_label`. Pick tags gained `tag_key`, the English rule name that picks the icon.
- **Catalogues:** ui catalogues for all 24 languages (ar, he, id, vi and hu are new). `catalogues/views/<code>.json` holds the translations of the Rust copy for these screens. backlogapp-76's Rust catalogues cover the rest.
- **Full RTL pass:** 361 stylesheet rules switched from left/right to logical sides by a script. It skips centring rules (`left: 50%` with `translate(-50%)`) and keyframes. The English screens were compared before and after: 21 screens in night, void and christmas, desktop and phone, with 0 changed pixels. Chart and timeline positions in components use `insetInlineStart`/`End` (38 places). Arrows and carets flip in RTL. `<html dir>` comes from `ShellPrefs.rtl`, and in dev from `?lang=ar|he`.
- **Plurals and numbers:** the Library match count and first run's "Count N games" use `tp()`. First-run numbers use `num()`, not a hard-coded `en-US`.
- **Website:** the Rewind sample pauses while hovered or focused, and has a "Pause the sample" button (WCAG 2.2.2).
- **Translated layouts in dev:** `?lang=de|fi|ru|ja|ar|hu` loads views built in that language (`fixtures/i18n/<code>/`, written by `write_language_scenes` and `write_settings_language_scenes`): Tonight, Library, the game card, Year (year and month), Rewind (year and month) and Settings. Other languages load only the UI catalogue.
- **Fixes from the translated layouts:**
  - The German, Italian, Dutch, Polish and Hungarian evening greetings used "night" words ("Samstagnacht"); they now use evening ones ("Samstagabend").
  - The German Rewind title "Next on your list" split mid-word. It is now shorter, and Rewind headings hyphenate (`hyphens: auto`) outside English.
  - "Durchgespielt" is now "Beendet", so it fits the phone Year card.
- **RTL in Rewind:** the left arrow, the left D-pad and the left half of the screen move forward. Number and unit stay together (`.rwa-count`), and big number displays isolate their direction, so "~3.5h" doesn't turn into "3.5h~".
- **Rewind's locked label:** "arrives on {date}" now uses the language's own date format, not "1 {month}", which couldn't decline.
- **Visual audit:** `--query` sets the theme and language, and the scene setups use structure and icons instead of English button names, so every scene runs in every language. Fixed findings:
  - Arctic deltas and store letters were at 3.66:1; they now use `--c-violet-light`.
  - Void: the highlighted session-length bucket lost its highlight colour to Void's grey for the shortest step, so its black label sat on dark grey at 3.48:1. The grey now skips the highlighted bucket.
  - The Library status mark's tap area is now 32px, and its focus ring is back (it pointed at the old `.lb-quick` class).
- **Terminology:** Refresh, Update and Sync are different words in every language. Czech is informal throughout. Arabic Refresh is إعادة جلب and Update is تحديث.
- **Second audit pass (sizes 1366, 360, Deck, TV, 200% zoom; high contrast in de and ar):**
  - Arctic's data blue `--c-violet` is now #277ca1 (4.68:1 as text), and its length step 3 matches.
  - Year's store cells and "% match" labels wrap. The balance labels' column grows from its 90px minimum when a language needs more.
  - Tonight's goal stats wrap on narrow screens.
  - The store info button is 32px.
  - The 200% zoom overflows that remain (button labels, Year waits) are the same in English. They are older than this round and are left for a zoom pass.
- **Performance:**
  - The fallback fonts for Japanese, Korean, Chinese, Arabic and Hebrew load after first paint. They load at once when the language needs them. Startup CSS went from 511 kB to 216 kB.
  - The moths and dust clear only where they drew, and the moths stamp a cached glow. Full-screen hosts draw at DPR 1. Rewind's opening went from 444 to 378 ms/s busy at 4× throttle.
- **French typography:** a narrow no-break space (U+202F) goes before ? ! : ; » and after «.
- **Large text:** the audit has a `zoom125` size, the largest text size people can pick ("Larger", 1.25). English and German are clean at it. `zoom150` and `zoom200` sit above anything a phone can reach, so their overflows are not treated as bugs.
- **First run** is also in the language fixtures (`write_first_run_language_scenes`). In German and Arabic every step fits, and Arabic mirrors.
- **Language picker:** Nenad chose B (2026-11-12). Built as the first row of Settings › Display: a `list` row kind from Rust (`settings_view/groups.rs`, options are `Lang::ALL` with native names) and `screens/settings/LanguagePicker.tsx`, a dialog with a search box. Each language is written in its own name and, below it, in the current language (the browser's `Intl.DisplayNames`, so no catalogue keys). Search matches the native name, that name, the English name and the code, ignoring accents. Picking saves the setting and reloads the app. The row wears the "This device only" chip. "Same as this device" waits for an `auto` value in the backend (backlogapp-76); the row shows it once Rust sends that option.

## Round 93: language picker, translation review, visual pass (2026-11-12)

- **Language picker built (design B).** "Same as this device" names the device's language even before it's chosen (`navigator.language` matched to Moth's list). The list fades at its cut-off edge. Default stays English (Nenad, 2026-11-12): machine drafts ship and improve from user feedback.
- **Translation review, all 24 languages** (ui and views catalogues):
  - each language now uses one term each for Update, Refresh, Sync, Tonight, Library, Up next, Set aside, session and goal, and one register throughout;
  - wrong meanings fixed ("Type" on the keyboard prompt, "Look", "Leaves {} on {}", "Recording", Up next vs Next);
  - leaks between languages removed;
  - about 5,000 proposed root-catalogue fixes handed to backlogapp-76.
- **Rewind is translated in every language** (Nenad, 2026-11-12, like Steam's Rückblick): de Rückblick, fr Rétrospective, es/pt Retrospectiva, it Retrospettiva, nl Terugblik, pl Podsumowanie, cs Ohlédnutí, ja 振り返り, ko 돌아보기; the rest already had their own word.
- **Refresh wording is open:** ru/uk/sv still say "re-read" (Перечитать, Läs om); a change to "fetch again" was proposed to 76 so all three files switch together.
- **Visual pass** in night en (desktop, phone, TV) and in de/fi/ru/ja/ar/hu/pl (desktop, phone): clean apart from the known grip and quick-set tap targets. The first-run heading now hyphenates long single words (ru "Отсканируйте", hu "számítógépeden") instead of overflowing on phones.

## Round 94: every language audited, header avatar, Christmas lights, goals from any game (2026-11-13)

- **All-language visual audit** (24 languages plus the long-text pseudo-language, desktop, 320px phone and TV, Night). Fixes:
  - Hours by month: when a language's month abbreviations don't fit their column (fr "janv.", hu "szept."), the axis shows every other month.
  - Needs you on phone: action buttons keep one line and the row stacks full-width buttons instead of wrapping text inside a 40px button.
  - First run: quiet text buttons wrap inside the column (nl was the one overflow; 76 also shortened the Dutch line).
  - The audit itself waits for the app shell and flags a blank page; under load it had audited blank pages as clean. The phone inbox opens without English labels.
  - Store-hours questions have per-language dev fixtures (`fixtures/i18n/<code>/placement.json`). Untranslated Rust text found on the way (the unmatched-game prompt, hour units in sentences) was fixed by backlogapp-76.
- **Header avatar:** its ring is drawn inside the 40px box in the header buttons' ring colour (it read as 42px and sat low), and it is 40px on phone too (was 44 beside a 40px bell).
- **Christmas:** brighter, larger bulbs with stronger halos and a warmer wash round the cover; a `snow` dust mode (white, larger, brighter specks) for Rewind and first run.
- **Goals before a release, from any game** (Nenad, 2026-11-12):
  - Set a goal on every wishlist game not out yet, in Release radar, See all upcoming and on the game's card (`CardActions.goal_before`, from moth-core). DLC still sets the goal on its base game.
  - The picker (`screens/tonight/GoalPicker.tsx`) is a dialog with search: Up next first in its order, then every owned game (playing first). Each row shows what decides the race ("11.7h left · 70%", "Never played · ~24h").
  - Polished over three rounds in all five themes on desktop, phone and TV: TV type sizes, 56px rows, small cover corners in round-tile themes. Arrow keys, Home and End work from a desktop keyboard (also in the language picker).
  - Release radar rows no longer stretch when something below them opens.

## Round 96: Needs your decision in every language (2026-11-13)

- **Card audit in all languages and themes** (desktop, phone 320, TV): no clipping. The "Needs your decision" block was English everywhere, but only because the dev fixture was hand-written. `decision_view::write_decisions_fixture` now writes `fixtures/i18n/<code>/decisions.json`, which `fixtureSync.ts` reads through `inLang`.
- **The rows' date** uses `day_label`, so German shows "15. Okt" and Japanese "10月15日". Lengths use `fhm_l`, the localised units.
- **The device sentence** joins with the language's own comma and full stop ("、" and "。" in Japanese). `{} says {}` is overridden in the views catalogues where the root draft said "message from" (ja, ko, hu, zh), and in de ("meldet", matching the other device sentences) and tr.
- **Arabic and Hebrew:** device names, game names and lengths are wrapped in bidi isolates (U+2068/U+2069) inside the sentence, so "Mira's PC يقول: 40m، Mira's phone …" reads in order. The `sides` keep the bare names.

- **Sync status from Rust:** the dev fixture had its own English, which no longer matched moth-core ("Everything is in sync" against "All your devices are up to date"). `sync_status::write_sync_status_fixtures` writes every frame (ok, syncing, waiting, far, paused, folder missing or read-only, empty, offline, network off) to `fixtures/sync-status/` and per language. `fixtureSync.ts` overlays its interactive state on top (rename, forget, folder, network). The audit has `sync-<frame>` scenes.
- **Sync status, translated:** the offline line was "Mira's phone offline." in English everywhere. It's now built in Rust as `offline` ("{} is offline." / "{} are offline.", taken from each language's longer offline sentence). The loading state's back link went through no `t()`, and only that state had a chevron; both now use `caret-left` with the label.
- **Units in ja, ko, zh, hu, ar:** `ui/<code>.json` had identity `{}m`, `{}h` and `{}h {}m`, which hid backlogapp-76's new root units (ui wins). They now match root: 1時間15分, 1시간 15분, 1小时15分钟, 1 ó 15 p, 1 س 15 د.
- **Phone header at 340px and below:** the title had `overflow: visible`, so "Einstellungen" and "Настройки" ran under the live pill. It now ends with an ellipsis; the back link below still names the page in full.

## Round 95: theme audit, Escape over a card (2026-11-13)

- **All scenes in Void and Arctic** (desktop and phone): Arctic clean; Void's goal "a week to make it" figure is a lighter red (#e0304a, 4.7:1 on black; the brand red is 4.1:1 at 22px on phone).
- **Escape with a dialog over the game card** (found by the audit: the card scene showed the Library):
  - A card opened from a link, with a question such as "3 games arrived" already on screen, took the Escape and closed under the dialog. Focus traps now have a rank: a side sheet ranks below a dialog, so it never takes Escape, Tab or first focus from a dialog that sits over it, whichever opened first.
  - One Escape closed both: the dialog's trap closed it synchronously and the sheet's trap, on the same node, then saw itself on top. The trap now stops the event for every other listener (`stopImmediatePropagation`).
  - When a dialog over a sheet closes, focus goes back into the sheet instead of the page.
  - The arrivals question registers its layer like the fill-hours question, and stays shown while its own layer is on top (it hid itself, which unregistered it, in a loop).
- **Needs you on TV:** rows overlapped into an unreadable stack. The TV `min-height` replaced the flex column's automatic minimum, so every row shrank to 64px inside the scrolling panel; rows no longer shrink (`flex: none`).
- **Store-hours dates in every language:** a range in one month drops the shared month from its first date only where the language's labels end in the same spaced month ("14 and 24 Sep", de "14. und 24. Sep", was "14 und"); others keep both dates whole (ja "9月14日と9月24日", was "14から9月24日"). German says "verteilt auf 2 Spiele" (was "bei 2 Spiele").
- **Unmatched programs** have per-language dev fixtures (`fixtures/i18n/<code>/unmatched.json`), so audits show their real wording.
- **Startup questions wait for Rewind:** "3 games arrived" and the fill-hours question no longer pop up over Rewind or onboarding; they appear once those close (`outranked` in `shell/keymap.ts`).
- **Korean particles in React text:** `t()` and `tp()` pick 을/를, 이/가, 은/는, 과/와 and (으)로 after a filled-in word from its last syllable (digits by their Korean reading, Latin letters ending in l/m/n as a final consonant), instead of showing "을(를)". Rust text gets the same from backlogapp-76's resolver.
- **Log a session at 320px and in RTL:** the Now / Earlier today / Yesterday / Pick a day options wrap between words instead of clipping (fi "Valitse päivä" was cut off), with tighter side padding so English stays on one line from 360px. In Arabic the select arrows sit on the left and the last game's Latin name truncates at its end. The log, swap and add-game dialogs have per-language dev fixtures.
- **Audit harness:** the "games arrived" question is dismissed with its Decide later button instead of Escape. Escape at the instant the dialog appeared, before its layer had registered, closed the game card underneath, so batch runs had been auditing the Library instead of the card scenes.

### Wishlist and Deals (2026-11-28)

Prices left the Wishlist panel for their own panel, "Deals" (Nenad, 2026-11-28; it replaces the one-panel "Wishlist with prices" of 2026-11-27).

**Wishlist** is a plain wishlist again.
- Every wishlist game and DLC, released and upcoming, no cap. The list scrolls inside the panel until the panel is opened big.
- Each row: cover, release date (with the year when it is not this year), name, "Out now" or "In 18 days", and the stores it is wishlisted on ("Steam · GOG").
- Sort by **Release date** (out newest first, then upcoming soonest first), **A to Z** or **Date added**. In Date added each row also says "Added 2 Nov 2025". The orders come from Rust as appid lists (`RadarView.orders`), so collation stays in Rust. Moth Main adds a wishlist added date (the store's own date where the import gives one, else the day Moth first saw the game).
- Add to queue, Alert me, Set a goal, See all and Open wishlist stay. See all has no prices and no "at its lowest price" filter any more.

**Deals** shows only what you could buy now: released wishlist games you do not own and released DLC for games you own, biggest discount first.
- A full-row panel by default (`tn_deals`, size `l`) so the list and the price story sit side by side. On a narrow panel or the phone the story opens under the tapped game and the list shows six with "Show all".
- Filters **On sale** (the default), **At its lowest price** and **All**, each with its count. The flags (`on_sale`, `at_lowest`) and the order come from Rust.
- The picked game: a verdict (Lowest ever, Good price, Fair price, Small discount, Full price), "€1.00 above its lowest ever", today's price with its discount and a link to the cheapest store, the meter from the lowest ever to the regular price, how often it goes on sale, a year of prices and the stores (three, the rest one tap away).
- **Colours.** Never red-to-green: the theme's own gradient by how close a price is to the lowest ever (`strength`, from Rust). Every price shows its discount percentage.
- **States.** Prices off ("Turn on prices" opens Settings › Stores › Prices), key refused ("Check the key"), checking (placeholder rows), nothing on sale ("Show all"), nothing to buy yet. "Prices by IsThereAnyDeal" is in every state.
- **Settings.** Stores › Prices: the IsThereAnyDeal key (nothing is sent without it) and "Prices for" country. Help & about › Data sources lists every service Moth reads.
- **On the game card** (Nenad, 2026-11-28). A wishlist game's card shows a **Price** section at the top of Overview, above the stats: the same story as the picked game in Deals, laid out one column. Only while the game is on the wishlist and out; once you own it the card is a normal card. Prices off or the key refused is one quiet line with "Turn on prices" or "Check the key". The store column is wide enough for "Epic Games Store" on one line, here and in Deals. Mock seam: `screens/card/CardPrice.tsx` looks the game up in the Deals fixture; the Developer gives the card its own `price: PriceItem | null`, set only for a released wishlist game.
- **Mock seam.** `screens/tonight/pricesView.ts` reads `api/fixtures/prices/view.json` (`PricesView`/`PriceItem`); `?prices=off|checking|error|nosale` shows the states and `?wishlist=empty` the empty Wishlist. The Wishlist's `stores`, `year`, `added_text` and `orders` are mock fields on the tonight fixtures. The Developer builds `PricesView` in moth-core on the existing prices code and wires it through `MothApi`.

### Settings stores and one source screen in first run (2026-12-02)

**Settings › Stores lists every store** (Nenad, 2026-12-02).
- PlayStation, Nintendo Switch and EA app are always rows with their Experimental tag. Connect turns experimental connectors on first, the way first run does. The switch is now "Use experimental connectors": off stops them refreshing and hides their games, but never hides the rows.
- The stores with no API show as chips under "Log by hand", without a Show button.
- A connected store's row is tinted in its brand colour, like the first-run cards.
- **Extra sources** after Prices holds the SteamGridDB and IGDB keys, each folded behind "Add key" with an "Optional · Off/On" tag. The Game lengths section is gone; Covers says "From your stores and Lutris. No key needed."

**First run: "Where do you play?" is one screen** (Nenad, 2026-12-02, replacing "Where do you play?" plus "Anywhere else?").
- Groups: Stores (Steam, Epic, GOG, itch.io), Consoles and other devices (Xbox, PlayStation, Nintendo and the pairing card), Optional (an IsThereAnyDeal price key, so deals work from the first evening).
- A games-found count with a bar per store sits beside the title; Continue says "Continue with 1,287 games".
- The shared-folder and nearby-device suggestions sit above the stores.
- Six dots instead of seven. A saved "Anywhere else?" step resumes on this screen.
- The page starts at the top instead of centring, so nothing is cut off on a tall page or a phone.

### Settings redesign (2026-12-02)

Nenad: Settings looked "all over the place", with too much text and panels holding too much or too little. The approved design is one short list per page, with details one level down.

- **Eight groups:**
  - Profile: picture, name and handle (Edit opens the full profile), devices, and Sync with a Sync now button and "How devices sync".
  - Stores
  - Recording
  - Look
  - Plan & alerts
  - Prices & covers
  - Privacy & data
  - Help & about
- **Rows** are a label plus a switch, a choice, a value or an arrow. The explaining line stays only where the label alone could mislead: other accounts, automatic reports, cover lookup, the public recap link. Each page has its title; sections are small labels over one quiet box of rows. "This device only" is a small icon, with its words in the tooltip.
- **Detail pages** (`DetailRow` → `DetailFor` in `Settings.tsx`, back button named for the group) hold today's full controls. Nothing was removed. They cover:
  - each healthy connected store
  - launchers
  - installed games and folders, emulated games, Proton, phone apps, save backups
  - the theme key
  - the price key, currency and shops
  - SteamGridDB and IGDB
  - the monthly recap's chips
  - back up, export and import
  - what Moth keeps and delete
  - licences and data sources
- **Stores** shows Connected (short rows in brand colours), Add a store (each with Connect), Log by hand chips, Launchers, Refresh automatically and Use experimental connectors. A store with a problem, or Steam without a key, keeps its full row in the list so the fix is one click away.
- **Look** shows the theme first, then the language, text size, effects, motion and contrast. Library and TV and controller follow.
- **Prices & covers:** prices and covers left Stores. The currency setting is still a country (stores price per country) but reads currency first, "€ Euro · Germany" (`prices_view::currency_of`).
- **Help & about** starts with Guides linking getmoth.app/guide.
- **Notification switches** read as the event ("A followed game comes out"). Their toasts keep the setting's name ("Release alerts turned on.").
