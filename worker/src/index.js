import { checkRequest, readBody, parseBundle, parseLookup, parseLookupBulk, fingerprint, summaryCode, maxBodyBytes, shouldOpenIssue, KNOWN_OS, ipGroup } from "./validate.js";
import { openIssue, addComment, label } from "./github.js";
import { lengths, lengthsBulk, Upstream } from "./igdb.js";

const HOUR = 3600;
const DAY = 86400;
const COMMENT_EVERY = HOUR;
const STALE_CLAIM = 600;
const NEW_ISSUES_PER_HOUR = 5;
const NEW_ISSUES_PER_DAY = 20;
const LOOKUP_MAX_BYTES = 4096;
const BULK_LOOKUP_MAX_BYTES = 32768;
const BUSY_RETRY_AFTER = "60";
const UPDATES_HOST = "updates.getmoth.app";
const MANIFEST_CACHE = "public, max-age=300";
const PLATFORMS = ["windows", "deb", "rpm", "appimage", "flatpak", "android", "linux"];
const COUNT_KEYS = ["p", "d", "w", "m", "n", "g"];
const MOTH_UA = /^Moth\/(\d+\.\d+\.\d+(?:-[a-z0-9.]+)?)$/;
let saltWarned = false;

const worker = {
  async fetch(request, env, ctx) {
    try {
      return await worker.handle(request, env, ctx);
    } catch (e) {
      console.error("unhandled", e && e.message);
      return json({ error: "storage_unavailable" }, 503);
    }
  },

  async handle(request, env, ctx) {
    const url = new URL(request.url);
    if (url.hostname === UPDATES_HOST) return worker.updates(request, env, ctx, url);
    if (url.pathname === "/health") return json({ ok: true });
    if (url.pathname !== "/v1/report" && url.pathname !== "/v1/lengths" && url.pathname !== "/v1/lengths/bulk") {
      return json({ error: "not_found" }, 404);
    }

    if (!env.IP_SALT) {
      if (!saltWarned) {
        saltWarned = true;
        console.error("ip_salt_missing");
      }
      return json({ error: "not_configured" }, 503);
    }
    if (url.pathname === "/v1/lengths") return worker.lengths(request, env);
    if (url.pathname === "/v1/lengths/bulk") return worker.lengthsBulk(request, env);

    const maxBytes = maxBodyBytes(env.MAX_BODY_BYTES);
    const bad = checkRequest(request, maxBytes);
    if (bad) return reply(bad);

    const ip = request.headers.get("cf-connecting-ip") || "unknown";
    const now = Math.floor(Date.now() / 1000);

    const ipKey = `ip:${await shortHash(ipGroup(ip) + env.IP_SALT)}`;
    if (!(await allow(env.DB, ipKey, limitOf(env.IP_LIMIT_PER_HOUR, 10), now))) {
      return json({ error: "rate_limited" }, 429, { "retry-after": "3600" });
    }

    const body = await readBody(request, maxBytes);
    if (body.error) return reply(body.error);
    const parsed = parseBundle(body.bytes);
    if (parsed.error) return reply(parsed.error);
    const { meta } = parsed;

    const fp = await fingerprint(meta);
    const callGithub = await allow(env.DB, `fp:${fp}`, limitOf(env.FINGERPRINT_LIMIT_PER_HOUR, 30), now);

    const id = crypto.randomUUID();
    const r2Key = `reports/${new Date(now * 1000).toISOString().slice(0, 10)}/${id}.json`;
    await env.DB.prepare(
      "INSERT INTO reports (id, fingerprint, kind, app_version, os, step, schema_version, created_at, size, r2_key, issue_number) VALUES (?,?,?,?,?,?,?,?,?,?,NULL)",
    )
      .bind(id, fp, meta.kind, meta.app_version, meta.os, meta.step, meta.schema_version, now, body.bytes.byteLength, r2Key)
      .run();
    try {
      await env.BUNDLES.put(r2Key, body.bytes, { httpMetadata: { contentType: "application/json" } });
    } catch (e) {
      console.error("r2_put_failed", e.message);
      await env.DB.prepare("DELETE FROM reports WHERE id = ?").bind(id).run();
      return json({ error: "storage_unavailable" }, 503);
    }

    const issue = await recordAndLink(env, { id, fp, meta, now, callGithub: callGithub && shouldOpenIssue(meta) });
    if (issue != null) await env.DB.prepare("UPDATE reports SET issue_number = ? WHERE id = ?").bind(issue, id).run();

    return json({ report_id: id, issue_number: issue }, 201);
  },

  async updates(request, env, ctx, url) {
    const manifest = url.pathname === "/v1/manifest.json";
    const get = request.method === "GET";
    if (request.method !== "GET" && request.method !== "HEAD") return json({ error: "method_not_allowed" }, 405, { allow: "GET, HEAD" });
    if (url.pathname === "/v1/count") {
      if (get) ctx.waitUntil(countCheck(request, env, url));
      return new Response(null, { status: 204, headers: { "cache-control": "no-store" } });
    }
    if (!manifest && url.pathname !== "/v1/manifest.json.sig") return json({ error: "not_found" }, 404);

    const object = await env.UPDATES.get(url.pathname.slice(1));
    if (!object) return json({ error: "not_found" }, 404);
    if (manifest && get) ctx.waitUntil(countCheck(request, env, url));
    const type = manifest ? "application/json" : object.httpMetadata?.contentType || "text/plain";
    return new Response(object.body, { headers: { "content-type": type, "cache-control": MANIFEST_CACHE } });
  },

  async lengths(request, env) {
    if (!env.IGDB_CLIENT_ID || !env.IGDB_CLIENT_SECRET) return json({ error: "not_configured" }, 503);
    const bad = checkRequest(request, LOOKUP_MAX_BYTES);
    if (bad) return reply(bad);

    const ip = request.headers.get("cf-connecting-ip") || "unknown";
    const now = Math.floor(Date.now() / 1000);
    const ipKey = `lengths:ip:${await shortHash(ipGroup(ip) + env.IP_SALT)}`;
    if (!(await allow(env.DB, ipKey, limitOf(env.LENGTHS_IP_LIMIT_PER_HOUR, 300), now))) {
      return json({ error: "rate_limited" }, 429, { "retry-after": "3600" });
    }

    const body = await readBody(request, LOOKUP_MAX_BYTES);
    if (body.error) return reply(body.error);
    const parsed = parseLookup(body.bytes);
    if (parsed.error) return reply(parsed.error);

    try {
      return json(await lengths(env, parsed.game, now));
    } catch (e) {
      if (!(e instanceof Upstream)) throw e;
      console.error("igdb", e.code);
      return json({ error: e.code }, e.status, e.status === 429 ? { "retry-after": BUSY_RETRY_AFTER } : {});
    }
  },

  async lengthsBulk(request, env) {
    if (!env.IGDB_CLIENT_ID || !env.IGDB_CLIENT_SECRET) return json({ error: "not_configured" }, 503);
    const bad = checkRequest(request, BULK_LOOKUP_MAX_BYTES);
    if (bad) return reply(bad);

    const body = await readBody(request, BULK_LOOKUP_MAX_BYTES);
    if (body.error) return reply(body.error);
    const parsed = parseLookupBulk(body.bytes);
    if (parsed.error) return reply(parsed.error);

    const ip = request.headers.get("cf-connecting-ip") || "unknown";
    const now = Math.floor(Date.now() / 1000);
    const ipKey = `lengths:ip:${await shortHash(ipGroup(ip) + env.IP_SALT)}`;
    if (!(await allow(env.DB, ipKey, limitOf(env.LENGTHS_IP_LIMIT_PER_HOUR, 300), now, HOUR, parsed.games.length))) {
      return json({ error: "rate_limited" }, 429, { "retry-after": "3600" });
    }

    try {
      return json(await lengthsBulk(env, parsed.games, now));
    } catch (e) {
      if (!(e instanceof Upstream)) throw e;
      console.error("igdb", e.code);
      return json({ error: e.code }, e.status, e.status === 429 ? { "retry-after": BUSY_RETRY_AFTER } : {});
    }
  },

  async scheduled(_event, env) {
    const cutoff = Math.floor(Date.now() / 1000) - Number(env.RETENTION_DAYS) * 86400;
    for (;;) {
      const { results } = await env.DB.prepare(
        "SELECT id, r2_key FROM reports WHERE created_at < ? AND r2_key IS NOT NULL LIMIT 500",
      )
        .bind(cutoff)
        .all();
      if (!results.length) break;
      await env.BUNDLES.delete(results.map((r) => r.r2_key));
      await env.DB.batch(results.map((r) => env.DB.prepare("UPDATE reports SET r2_key = NULL WHERE id = ?").bind(r.id)));
    }
    const old = Math.floor(Date.now() / 1000) - 2 * DAY;
    await env.DB.prepare("DELETE FROM rate WHERE window < ?").bind(Math.floor(old / HOUR)).run();
    await env.DB.prepare("DELETE FROM igdb_cache WHERE expires_at < ?").bind(Math.floor(Date.now() / 1000)).run();
  },
};

export default worker;

async function recordAndLink(env, { id, fp, meta, now, callGithub }) {
  if (!callGithub) {
    await env.DB.prepare("UPDATE issues SET count = count + 1, last_seen = ? WHERE fingerprint = ?").bind(now, fp).run();
    const known = await env.DB.prepare("SELECT issue_number FROM issues WHERE fingerprint = ?").bind(fp).first();
    return known ? known.issue_number : null;
  }

  const claim = await env.DB.prepare(
    "INSERT OR IGNORE INTO issues (fingerprint, issue_number, count, first_seen, last_seen) VALUES (?, NULL, 1, ?, ?)",
  )
    .bind(fp, now, now)
    .run();

  let claimed = claim.meta.changes === 1;
  if (!claimed) {
    const stale = await env.DB.prepare(
      "UPDATE issues SET first_seen = ?, last_seen = ?, count = count + 1 WHERE fingerprint = ? AND issue_number IS NULL AND first_seen < ?",
    )
      .bind(now, now, fp, now - STALE_CLAIM)
      .run();
    claimed = stale.meta.changes === 1;
  }

  if (claimed) {
    if (!(await newIssueBudget(env.DB, now))) {
      await env.DB.prepare("DELETE FROM issues WHERE fingerprint = ? AND issue_number IS NULL").bind(fp).run();
      return null;
    }
    try {
      const number = await openIssue(env, {
        title: `[${meta.kind}] ${meta.step} (v${meta.app_version})`.slice(0, 120),
        body: issueBody({ id, fp, meta }),
        labels: [label("kind", meta.kind), label("v", meta.app_version), ...(KNOWN_OS.includes(meta.os) ? [label("os", meta.os)] : [])],
      });
      await env.DB.prepare("UPDATE issues SET issue_number = ? WHERE fingerprint = ?").bind(number, fp).run();
      return number;
    } catch (e) {
      console.error("github_issue_failed", e.message);
      await env.DB.prepare("DELETE FROM issues WHERE fingerprint = ? AND issue_number IS NULL").bind(fp).run();
      return null;
    }
  }

  await env.DB.prepare("UPDATE issues SET count = count + 1, last_seen = ? WHERE fingerprint = ?").bind(now, fp).run();
  const row = await env.DB.prepare(
    "SELECT issue_number, count, last_comment_at, reported_at_last_comment FROM issues WHERE fingerprint = ?",
  )
    .bind(fp)
    .first();
  if (!row || row.issue_number == null) return row ? row.issue_number : null;

  if (now - row.last_comment_at >= COMMENT_EVERY) {
    const won = await env.DB.prepare(
      "UPDATE issues SET last_comment_at = ?, reported_at_last_comment = ? WHERE fingerprint = ? AND last_comment_at = ?",
    )
      .bind(now, row.count, fp, row.last_comment_at)
      .run();
    if (won.meta.changes === 1) {
      const added = row.count - row.reported_at_last_comment;
      try {
        await addComment(env, row.issue_number, `+${added} more report${added === 1 ? "" : "s"} (${row.count} total). Latest report ID: \`${id}\`.`);
      } catch {
        await env.DB.prepare("UPDATE issues SET last_comment_at = ?, reported_at_last_comment = ? WHERE fingerprint = ?")
          .bind(row.last_comment_at, row.reported_at_last_comment, fp)
          .run();
      }
    }
  }
  return row.issue_number;
}

function issueBody({ id, fp, meta }) {
  return [
    summaryCode(meta.summary),
    "",
    "| | |",
    "|---|---|",
    `| Problem | \`${meta.kind}\` |`,
    `| Step | \`${meta.step}\` |`,
    `| App version | \`${meta.app_version}\` |`,
    `| OS | \`${meta.os}\` |`,
    `| Report ID | \`${id}\` |`,
    `| Fingerprint | \`${fp}\` |`,
    "",
    "_Opened automatically from a scrubbed report. The full bundle is private to the maintainer._",
  ].join("\n");
}

function sendsFlags(version) {
  const [major, minor, patch] = version.split("-")[0].split(".").map(Number);
  return major > 0 || minor > 1 || (minor === 1 && patch >= 4);
}

function countFlags(request, url) {
  const ua = MOTH_UA.exec(request.headers.get("user-agent") || "");
  if (!ua) return null;
  const q = url.searchParams;
  if (url.pathname === "/v1/manifest.json" && !COUNT_KEYS.some((k) => q.has(k))) {
    return sendsFlags(ua[1]) ? null : { platform: "unknown", version: ua[1], d: 0, w: 0, m: 0, n: 0, g: 0 };
  }
  const platform = q.get("p");
  const [d, w, m, n] = ["d", "w", "m", "n"].map((k) => q.get(k));
  const g = q.get("g");
  const bit = (v) => v === "0" || v === "1";
  if (!PLATFORMS.includes(platform) || ![d, w, m, n].every(bit) || !/^[0-5]$/.test(g)) return null;
  if (w === "0" && g !== "0") return null;
  return { platform, version: ua[1], d: Number(d), w: Number(w), m: Number(m), n: Number(n), g: Number(g) };
}

async function countCheck(request, env, url) {
  try {
    const flags = countFlags(request, url);
    if (!flags || !env.IP_SALT) return;
    const now = Math.floor(Date.now() / 1000);
    const ip = request.headers.get("cf-connecting-ip") || "unknown";
    const ipKey = `count:ip:${await shortHash(ipGroup(ip) + env.IP_SALT)}`;
    if (!(await allow(env.DB, ipKey, limitOf(env.COUNT_IP_LIMIT_PER_HOUR, 20), now))) return;
    const day = new Date(now * 1000).toISOString().slice(0, 10);
    const share = flags.w === 1 ? 1 / Math.max(flags.g, 1) : 0;
    await env.DB.prepare(
      "INSERT INTO active_daily (day, platform, version, checks, day_first, week_first, month_first, new_installs, people_share) VALUES (?,?,?,1,?,?,?,?,?) ON CONFLICT(day, platform, version) DO UPDATE SET checks = checks + 1, day_first = day_first + excluded.day_first, week_first = week_first + excluded.week_first, month_first = month_first + excluded.month_first, new_installs = new_installs + excluded.new_installs, people_share = people_share + excluded.people_share",
    )
      .bind(day, flags.platform, flags.version, flags.d, flags.w, flags.m, flags.n, share)
      .run();
  } catch {
    console.error("count_failed");
  }
}

async function allow(db, key, limit, now, period = HOUR, cost = 1) {
  const window = Math.floor(now / period) * (period / HOUR);
  const row = await db
    .prepare(
      "INSERT INTO rate (key, window, count) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET count = CASE WHEN window <> excluded.window THEN excluded.count WHEN count > ? THEN count ELSE count + excluded.count END, window = excluded.window RETURNING count",
    )
    .bind(key, window, cost, limit)
    .first();
  return row.count <= limit;
}

async function newIssueBudget(db, now) {
  return (
    (await allow(db, "gh:new", NEW_ISSUES_PER_HOUR, now)) && (await allow(db, "gh:new:day", NEW_ISSUES_PER_DAY, now, DAY))
  );
}

async function shortHash(text) {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(d)].slice(0, 12).map((b) => b.toString(16).padStart(2, "0")).join("");
}

function reply(f) {
  return json({ error: f.error }, f.status);
}

function json(data, status = 200, extra = {}) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store", ...extra },
  });
}

function limitOf(value, fallback) {
  const n = Number(value);
  return Number.isFinite(n) && n > 0 ? n : fallback;
}
