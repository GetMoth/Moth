# Moth report ingestion (A77b) and lengths relay

A free-tier Cloudflare Worker at `https://reports.getmoth.app/v1/report`. The app posts a scrubbed
report bundle; the Worker validates it, stores it privately, and opens or updates one GitHub issue
per distinct problem. The endpoint is optional: the app works fully without it and reaches it only
through its one backend-seam module.

## Request

`POST /v1/report`, `Content-Type: application/json`, body at most 256 KB.
Success is `201 {"report_id": "...", "issue_number": 123}` (`issue_number` is `null` if GitHub was
unreachable, the report is not eligible for an issue, or the issue caps were hit; the report is still
stored). Errors are `{"error": "<code>"}`: 400 (`invalid_json`, `not_utf8`), 404 (`not_found`, any
path other than `/v1/report`, `/v1/lengths` and `/health` on `reports.getmoth.app`), 405, 411, 413, 415, 422, 429 (per-IP only, with
`Retry-After`), 503 (`not_configured` when `IP_SALT` is missing, `storage_unavailable` when the R2
write fails).

## Lengths relay: `POST /v1/lengths` (0.1.3)

HowLongToBeat answers with a bot check that Moth never tries to pass, so IGDB is the length source
for most people. This route holds one Moth IGDB key so nobody has to make a Twitch key. The app's
address for it is `moth_core::igdb::RELAY_URL`; an empty address switches it off in the app.

IGDB's terms (their business lead, 2026-12-11): IGDB data may not be passed on as-is through Moth's
own API, and the app must credit IGDB where it shows IGDB's lengths. So the Worker never returns
IGDB's rows (no ids, names, alternative names or raw times): it does the matching itself and answers
only the matched game's three lengths in hours.

- **Request:** `Content-Type: application/json`, at most 4 KB, `{"name": "Hades", "steam": "1145360"}`.
  `name` is 1-200 code points; `steam` is optional, a Steam appid of 1-12 digits. One game per
  request: the app already looks games up one at a time, 1.2 s apart.
- **Matching (`src/igdb.js`), the same steps as the app's keyed lookup (`src-tauri/src/igdb.rs`
  `lookup`):** with `steam`, `external_games` for that appid; when IGDB names a game, its times and
  nothing else. Otherwise the name search IGDB gets from the app too (quotes, backslashes and control
  characters dropped, whitespace collapsed, `limit 10`), and the one clear match by the app's rule
  (`moth_core::igdb::parse_search` over `moth_core::lutris_match::best_match`: main names first, then
  alternative names, two equally good answers mean none), matched against the name as sent. Then
  `game_time_to_beats` for that one game. Hours as `moth_core::igdb::parse_times`: `hastily` is
  `main`, `normally` `extra`, `completely` `full`, seconds / 3600 rounded to 2 decimals (exact ties to
  even, like Rust's formatting), anything not above 0 is `null`.
- **Drift guard:** the rule lives in Rust and here, so both run the same cases from
  `moth-core/testdata/name_match_cases.json` (`test/lengths.test.js` and moth-core's
  `igdb::tests::the_shared_match_cases_hold`). A change to either copy changes that file and both.
- **Answer:** `200` with `{"lengths": {"main": 10, "extra": 15.5, "full": null}}` when a game matched
  and IGDB has at least one of its times, else `{"lengths": null}`. Errors are
  `{"error": "<code>"}`: 400 `invalid_json`, 405, 411, 413, 415, 422 (`body_must_be_object`,
  `invalid_name`, `invalid_steam`), 429 (`rate_limited` per address with `Retry-After: 3600`, or
  `busy` with `Retry-After: 60` when IGDB or Moth's IGDB budget is full), 502 (`upstream_failed`,
  `upstream_unreachable`, `upstream_unreadable`), 503 (`not_configured` without `IP_SALT`,
  `IGDB_CLIENT_ID` or `IGDB_CLIENT_SECRET`; `upstream_refused` when Twitch or IGDB refuses Moth's key).
- **Cache (D1 `igdb_cache`):** the final answer, never IGDB's rows: `v2:steam:<appid>` holds
  `{"lengths": ...}` for a Steam game IGDB knows, or `null` when IGDB does not know the appid (the
  name is then looked up); `v2:name:<normalised name>|<search text in lower case>` holds
  `{"lengths": ...}`. 30 days when lengths were found, 7 days otherwise, so misses do not ask IGDB
  again on every sync. A hit costs no IGDB request. The daily cron deletes expired rows.
- **Token (D1 `igdb_token`, one row):** Twitch client credentials, kept until 5 minutes before Twitch
  says it ends. A 401 from IGDB deletes it, fetches a new one and repeats the call once.
- **IGDB's limits (4 requests a second, 8 open):** isolates share no memory, so every IGDB call first
  takes one from a D1 counter (`rate` row `igdb:second`) of 2 per clock second. Two fixed one-second
  windows can meet inside one second, so 2 per window is never more than 4 in any second. A call
  that finds the second spent waits for the next one, up to 3 tries, then the request gets 429
  `busy`. Every IGDB and Twitch call is aborted after 2 s, so at most 4 a second times 2 s = 8 are
  ever open. IGDB's own 429 also becomes 429 `busy`.
- **Per address:** `LENGTHS_IP_LIMIT_PER_HOUR` (300) requests an hour, counted in the same `rate`
  table under a salted hash of the address (IPv6 by /64), key prefix `lengths:ip:`; cache hits count.
- **Privacy:** no address and no request body is logged or stored. The only things stored are the
  salted address hash in the hourly counter and the cache keys above (a Steam appid, a game name)
  with the lengths answered. Nothing ties a cache row to who asked. The only log line
  is the error code (`igdb busy`). Tested in `test/lengths.test.js`.

### Many games at once: `POST /v1/lengths/bulk` (0.1.6)

- **Request:** at most 32 KB, `{"games": [{"name": .., "steam": ..}, ..]}`, 1 to 25 games under the
  single route's rules. Each game counts as one request against the per-address limit.
- **Answer:** `{"results": [..]}` in the order sent: `{"lengths": ..}` as above, or `null` for a game
  this request did not get to. `retry_after` (seconds) is added when IGDB got busy partway; when
  nothing could be answered it is 429 `busy`. The cache is the single route's.
- **IGDB calls:** one `external_games` and one `game_time_to_beats` call for all the Steam games, then
  a search per name, at most 8 (`BULK_MAX_SEARCHES`), and one `game_time_to_beats` for their matches.
  Every IGDB call takes 2 to 4 D1 queries and a free Worker gets 50 per request, so 25 searches would
  fail. The matches are looked up even when a later search was refused, so a retry starts further on.
  The app sends games without a Steam appid 8 at a time.

## Update routes and the user count: `updates.getmoth.app` (0.1.4)

`updates.getmoth.app` is an R2 custom domain on the bucket `moth-updates` (filled by
`.github/workflows/mirror.yml`) and stays one. This Worker only has two plain zone routes on it
(`wrangler.jsonc`, `zone_name` getmoth.app), so downloads and everything else never reach it:

- `updates.getmoth.app/v1/manifest.json*` serves the R2 object `v1/manifest.json` (`application/json`,
  `cache-control: public, max-age=300`, 404 if missing). The app adds `?p=..&d=..&w=..&m=..&n=..&g=..`
  to the daily update check.
- `updates.getmoth.app/v1/count*` answers `204`. The app calls it with the same query when no update
  check is due.

Cloudflare matches a route pattern against the whole URL including the query string, and a pattern
may not contain a query, so the trailing `*` is the only way to match the app's request; it also
matches `/v1/manifest.json.sig`, which the Worker therefore serves from the same R2 object (stored
content type, same cache header) and never counts. Any other path on the host answers 404. The
Worker has no stats route of any kind.

**Counting** (`ctx.waitUntil`, after the answer is sent; a failure is swallowed and logged as
`count_failed` only, so counting can never fail a check). A request counts when its user agent is
`Moth/<semver>` and `p` is one of `windows deb rpm appimage flatpak android linux`, `d w m n` are `0`
or `1`, and `g` is `0` to `5` (`g` must be `0` when `w` is `0`). A manifest request with no count
parameter at all counts as platform `unknown` with checks only (installs from before 0.1.4). Anything
else is served and not counted. Each address is counted at most `COUNT_IP_LIMIT_PER_HOUR` (20) times
an hour, in the `rate` table under `count:ip:<salted hash of the address>` (IPv6 by /64), the same
window as the lengths relay.

**Stored:** one row per day, platform and version in `active_daily`, only totals: `checks`,
`day_first`, `week_first`, `month_first`, `new_installs`, and `people_share` (the sum of
`1 / max(g, 1)` over the weekly sends, so a person with three synced devices adds 1 in total). No
address, no ID, no timestamp finer than the UTC day. The only per-address thing is the salted hash in
`rate`, which the daily cron deletes after 2 days, as for every other route.

**Reading the numbers (Nenad only, no endpoint):**

```
npx wrangler d1 execute moth-reports --remote --command "SELECT day, SUM(checks) AS checks, SUM(day_first) AS daily_active FROM active_daily GROUP BY day ORDER BY day DESC LIMIT 14"
npx wrangler d1 execute moth-reports --remote --command "SELECT SUM(week_first) AS devices_this_week, ROUND(SUM(people_share), 1) AS people_this_week FROM active_daily WHERE day >= date('now', '-6 days')"
npx wrangler d1 execute moth-reports --remote --command "SELECT strftime('%Y-%m', day) AS month, SUM(month_first) AS monthly_active, SUM(new_installs) AS new_installs FROM active_daily GROUP BY month ORDER BY month DESC"
npx wrangler d1 execute moth-reports --remote --command "SELECT platform, version, SUM(week_first) AS devices_this_week FROM active_daily WHERE day >= date('now', '-6 days') GROUP BY platform, version ORDER BY devices_this_week DESC"
```

`week_first` is sent once per ISO week, so for a calendar week sum it over that week's days (the
`-6 days` window above can straddle two ISO weeks; use `strftime('%Y-%W', day)` to group exactly).

## Bundle schema v1 (matches A77a)

Required top-level fields; anything else in the object is kept in the stored bundle untouched.

| Field | Rule |
|---|---|
| `schema_version` | integer, must be in `SCHEMA_VERSIONS` (`src/validate.js`), now `[1]` |
| `kind` | problem kind, `[A-Za-z0-9_.:+-]`, 1-64 chars, starts alphanumeric |
| `app_version` | same token rule, e.g. `0.9.2` |
| `os` | same token rule, e.g. `linux`, `windows` |
| `step` | failing step, same token rule |
| `summary` | scrubbed one-liner, 1-500 chars; the only text that reaches the public issue |

Optional extras are stored untouched but size-checked: `log_tail` (up to 200 lines of 300 chars), `sync_trace` (up to 60), `note` (up to 2000 chars), `state` (object).

Also enforced: valid UTF-8 JSON object, nesting depth 12, 20,000 nodes, strings up to 20,000
characters (all lengths count Unicode code points, like the app), no executable magic bytes (MZ, ELF, Mach-O, `#!`, ZIP). The app must scrub before
sending; the Worker does not try to detect personal data in the rest of the bundle.

## Behaviour

- **Fingerprint** = first 128 bits of SHA-256 over `kind, app_version, schema_version, step`.
- **Rate limits** (D1 counters, per hour): 10 per IP (stored as a salted hash; IPv6 addresses are
  grouped by /64 first). A counter stops incrementing once over its limit. Only the IP limit refuses a
  request. The fingerprint counter (30 per hour) never refuses storage: past it the report is still
  stored but GitHub is not called (no comment, no issue), so one noisy problem cannot lock out other
  users.
  KV is not used: its free tier allows only 1,000 writes a day, which would break the limiter at
  roughly 500 reports. D1 allows 100,000 row writes a day.
- **Storage:** the `reports` row is inserted first, then the bundle goes to R2
  (`reports/<date>/<id>.json`); if the R2 write fails the row is deleted and the request gets 503.
- **GitHub:** the first report for a fingerprint opens an issue only if `kind` is in the known list
  (`ISSUE_KINDS` in `src/validate.js`: the problem kinds plus the error-catalog tokens) and
  `app_version` is semver; other reports are stored without an issue. New issues are capped globally
  at 5 per hour and 20 per day (rate keys `gh:new`, `gh:new:day`); past the cap the report is stored
  and no issue is opened. Labels are `kind:`, `v:` and `os:` (only for known OS names), never the free-form
  `step`. The body is the scrubbed summary in an inline code span (so GitHub cannot linkify or
  cross-reference it) plus a table and the report ID, never the bundle. Later reports increment the
  count and add a "+N more" comment at most once an hour. An issue claim that never got a number
  (Worker died mid-call) is re-claimed after 10 minutes.
- **Retention:** a daily cron deletes bundles older than `RETENTION_DAYS` (90) from R2. Metadata
  rows stay.

## Deploy (needs Nenad: Cloudflare and GitHub logins)

All commands run in `worker/`. Nothing secret goes in the repo.

1. `npm i -D wrangler` (or use `npx wrangler`), then `npx wrangler login`.
2. `npx wrangler r2 bucket create moth-report-bundles`
3. `npx wrangler d1 create moth-reports`, copy the printed `database_id` into `wrangler.jsonc`.
4. `npx wrangler d1 execute moth-reports --remote --file schema.sql`
5. `GITHUB_REPO` is already set to `GetMoth/Moth` in `wrangler.jsonc`. The token in step 6 must be scoped to that repo.
6. Create a fine-grained GitHub token: only the Moth repo, permission **Issues: read and write**,
   nothing else. Then `npx wrangler secret put GITHUB_TOKEN` and paste it.
7. Required: `npx wrangler secret put IP_SALT` with a long random string. Without it the Worker
   answers every report with 503 `not_configured`.
8. `npx wrangler deploy`. The custom domain `reports.getmoth.app` is created automatically because
   getmoth.app is already in this Cloudflare account.
9. Smoke test: `curl -X POST https://reports.getmoth.app/v1/report -H 'content-type: application/json' -d '{"schema_version":1,"kind":"user_report","app_version":"0.0.1","os":"linux","step":"smoke","summary":"Smoke test."}'`
   Expect 201 and a new issue; close it afterwards.
10. Add an R2 lifecycle rule as a backstop for the cron: expire objects with prefix `reports/` after
    90 days (`npx wrangler r2 bucket lifecycle add moth-report-bundles --expire-days 90 --prefix reports/`,
    or in the dashboard).
11. Lengths relay: create an application at dev.twitch.tv (Client type Confidential), then
    `npx wrangler secret put IGDB_CLIENT_ID` and `npx wrangler secret put IGDB_CLIENT_SECRET`. Apply
    `schema.sql` again (step 4; it only adds the `igdb_cache` and `igdb_token` tables). Smoke test:
    `curl -X POST https://reports.getmoth.app/v1/lengths -H 'content-type: application/json' -d '{"name":"Celeste"}'`
    (expect `{"lengths": {...}}`). A Worker from before the `v2:` cache keys kept IGDB's raw answers
    under `steam:`, `search:` and `times:`; delete them once after deploying:
    `npx wrangler d1 execute moth-reports --remote --command "DELETE FROM igdb_cache WHERE key NOT LIKE 'v2:%'"`.
12. User count: `npx wrangler d1 execute moth-reports --remote --file schema.sql` (adds `active_daily`;
    safe to repeat), then `npx wrangler deploy`, which adds the two `updates.getmoth.app` routes and
    the `UPDATES` binding. Smoke test: `curl -sA Moth/0.1.4 'https://updates.getmoth.app/v1/count?p=linux&d=0&w=0&m=0&n=0&g=0' -o /dev/null -w '%{http_code}'` (expect 204), and the manifest still verifies
    against its `.sig`.
13. The fine-grained GitHub token expires. Note its expiry date and rotate it
    (`npx wrangler secret put GITHUB_TOKEN`) before then, or issues silently stop being opened
    (reports are still stored).

Counts (`/v1/counts`) are on hold and not implemented. The `counts` and `count_seen` tables were
removed from `schema.sql`; an existing D1 that still has them can drop them with
`npx wrangler d1 execute moth-reports --remote --command "DROP TABLE IF EXISTS counts; DROP TABLE IF EXISTS count_seen;"`.

Local checks: `npm test` (validation, fingerprint, sanitising; the lengths route against an in-memory
`node:sqlite` stand-in for D1 and a stubbed `fetch`, Node 22.5 or later). `npx wrangler dev` needs the
bindings above.

## Open questions

- 90-day retention: confirm with Nenad.
- Labels are created by GitHub on first use; pre-create them if you want colours.
- The `kind`/`step` values come from the app's error catalog (A76).
