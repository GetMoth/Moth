# Moth report ingestion (A77b)

A free-tier Cloudflare Worker at `https://reports.getmoth.app/v1/report`. The app posts a scrubbed
report bundle; the Worker validates it, stores it privately, and opens or updates one GitHub issue
per distinct problem. The endpoint is optional: the app works fully without it and reaches it only
through its one backend-seam module.

## Request

`POST /v1/report`, `Content-Type: application/json`, body at most 256 KB.
Success is `201 {"report_id": "...", "issue_number": 123}` (`issue_number` is `null` if GitHub was
unreachable, the report is not eligible for an issue, or the issue caps were hit; the report is still
stored). Errors are `{"error": "<code>"}`: 400 (`invalid_json`, `not_utf8`), 404 (`not_found`, any
path other than `/v1/report` and `/health`), 405, 411, 413, 415, 422, 429 (per-IP only, with
`Retry-After`), 503 (`not_configured` when `IP_SALT` is missing, `storage_unavailable` when the R2
write fails).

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
11. The fine-grained GitHub token expires. Note its expiry date and rotate it
    (`npx wrangler secret put GITHUB_TOKEN`) before then, or issues silently stop being opened
    (reports are still stored).

Counts (`/v1/counts`) are on hold and not implemented. The `counts` and `count_seen` tables were
removed from `schema.sql`; an existing D1 that still has them can drop them with
`npx wrangler d1 execute moth-reports --remote --command "DROP TABLE IF EXISTS counts; DROP TABLE IF EXISTS count_seen;"`.

Local checks: `npm test` (validation, fingerprint, sanitising). `npx wrangler dev` needs the
bindings above.

## Open questions

- 90-day retention: confirm with Nenad.
- Labels are created by GitHub on first use; pre-create them if you want colours.
- The `kind`/`step` values come from the app's error catalog (A76).
