# Visual audit

Playwright audit of every screen at desktop (1440x900), ultrawide (3440x1440), phone (390x844) and TV (1920x1080, `?tv=1`).
Backend is the app's own fixtures (`?scene=`, `?firstrun=`), so no data is needed.

```
(cd app && AUDIT_PORT=1421 ./node_modules/.bin/vite --config ../scripts/visual/vite.config.ts --host 127.0.0.1) &   # bash; in fish run it in its own terminal from app/
. scripts/visual/env.sh
env -u LD_LIBRARY_PATH AUDIT_PORT=1421 node scripts/visual/run.mjs --scenes tonight,year-* --sizes desktop,phone --json out.json
```

`vite.config.ts` sets `server.fs.allow` to `app/` plus the real path of `node_modules` (never the repo root: it holds gitignored secrets) and `strictPort`, so a second audit server fails loudly instead of moving to another port. It exists so a symlinked `app/node_modules` (a worktree) still serves the bundled fonts;
without it the fonts 403 and every icon renders as a wrong glyph. `env.sh` points at the pinned browsers the Playwright MCP uses;
the downloaded `~/.cache/ms-playwright` chromium does not start on NixOS. `audit.js` is one async function so the Playwright MCP
can run it too (`browser_run_code_unsafe`), like `scripts/perf/bench.js`.

## What it checks (per scene and size)

- page and element overflow to the right, clipped text, raw `undefined` / `NaN` / `null` / `[object Object]` in the visible text
- tap targets under 32px (desktop) or 44px (phone, TV). A hit area widened with an absolutely placed `::before` / `::after` (negative insets) counts at its widened size. The panel grip is exempt: it sits in the 16px gutter between panels, where a wider area would cover the neighbour's resize edge, and the panel head drags the panel too
- text contrast under 4.5:1 (3:1 for large text), and text colours darker than `#b4aecb` (the secondary-text floor)
- font families outside Unbounded / Instrument Sans / Geist Mono / Phosphor, fonts that failed to load, any request to a host other than localhost, the Steam cover CDN or lutris.net (the demo's custom cover for Zenless Zone Zero, as a user would pick it)
- console errors and page errors
- keyboard focus ring on the first 30 Tab stops
- panel grid: 16px gap, no overlap, expand one panel and close it, and every row of panels fills to the grid's right edge

Exit code 1 when anything is found, 2 when the server on the base URL is not this checkout's (the Playwright MCP route has no such probe: check the port yourself). A bug found by a review round gets a check here or a test in `app/src`, noted in `review/` or `docs/design-polish/README.md`.
