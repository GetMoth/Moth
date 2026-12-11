const TOKEN_URL = "https://id.twitch.tv/oauth2/token";
const API = "https://api.igdb.com/v4";
const STEAM_SOURCE = 1;
const SEARCH_LIMIT = 10;
const PER_SECOND = 2;
const BUDGET_TRIES = 3;
const TIMEOUT_MS = 2000;
const TOKEN_MARGIN = 300;
const FOUND_FOR = 30 * 86400;
const MISSING_FOR = 7 * 86400;

export class Upstream extends Error {
  constructor(status, code) {
    super(code);
    this.status = status;
    this.code = code;
  }
}

export async function lengths(env, { steam, name }, now) {
  const out = {};
  if (steam) {
    out.external_games = await cached(env, `steam:${steam}`, "external_games", `fields game; where external_game_source = ${STEAM_SOURCE} & uid = "${steam}"; limit 1;`, now);
    const game = out.external_games.map((r) => r && r.game).find(Number.isInteger);
    if (game !== undefined) {
      out.game_time_to_beats = await times(env, [game], now);
      return out;
    }
  }
  out.games = await cached(env, `search:${name.toLowerCase()}`, "games", `search "${name}"; fields name,alternative_names.name; limit ${SEARCH_LIMIT};`, now);
  const ids = [...new Set(out.games.map((r) => r && r.id).filter(Number.isInteger))].sort((a, b) => a - b);
  out.game_time_to_beats = ids.length ? await times(env, ids, now) : [];
  return out;
}

function times(env, ids, now) {
  return cached(env, `times:${ids.join(",")}`, "game_time_to_beats", `fields game_id,hastily,normally,completely; where game_id = (${ids.join(",")}); limit ${ids.length};`, now);
}

async function cached(env, key, endpoint, body, now) {
  const row = await env.DB.prepare("SELECT answer FROM igdb_cache WHERE key = ? AND expires_at > ?").bind(key, now).first();
  if (row) return JSON.parse(row.answer);
  const answer = await ask(env, endpoint, body, now);
  await env.DB.prepare(
    "INSERT INTO igdb_cache (key, answer, expires_at) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET answer = excluded.answer, expires_at = excluded.expires_at",
  )
    .bind(key, JSON.stringify(answer), now + (answer.length ? FOUND_FOR : MISSING_FOR))
    .run();
  return answer;
}

async function ask(env, endpoint, body, now) {
  let res = await call(env, endpoint, body, await token(env, now));
  if (res.status === 401) {
    await env.DB.prepare("DELETE FROM igdb_token").run();
    res = await call(env, endpoint, body, await token(env, now));
  }
  if (res.status === 429) throw new Upstream(429, "busy");
  if (res.status === 401 || res.status === 403) throw new Upstream(503, "upstream_refused");
  if (!res.ok) throw new Upstream(502, "upstream_failed");
  const answer = await res.json().catch(() => null);
  if (!Array.isArray(answer)) throw new Upstream(502, "upstream_unreadable");
  return answer;
}

async function call(env, endpoint, body, bearer) {
  if (!(await budget(env.DB))) throw new Upstream(429, "busy");
  try {
    return await fetch(`${API}/${endpoint}`, {
      method: "POST",
      headers: { "client-id": env.IGDB_CLIENT_ID, authorization: `Bearer ${bearer}`, accept: "application/json", "content-type": "text/plain" },
      body,
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
  } catch {
    throw new Upstream(502, "upstream_unreachable");
  }
}

async function budget(db) {
  for (let tries = 1; ; tries++) {
    const second = Math.floor(Date.now() / 1000);
    const row = await db
      .prepare(
        "INSERT INTO rate (key, window, count) VALUES ('igdb:second', ?, 1) ON CONFLICT(key) DO UPDATE SET count = CASE WHEN window <> excluded.window THEN 1 WHEN count > ? THEN count ELSE count + 1 END, window = excluded.window RETURNING count",
      )
      .bind(second, PER_SECOND)
      .first();
    if (row.count <= PER_SECOND) return true;
    if (tries >= BUDGET_TRIES) return false;
    await new Promise((resolve) => setTimeout(resolve, 1000 - (Date.now() % 1000)));
  }
}

async function token(env, now) {
  const row = await env.DB.prepare("SELECT token FROM igdb_token WHERE id = 1 AND expires_at > ?").bind(now).first();
  if (row) return row.token;
  let res;
  try {
    res = await fetch(TOKEN_URL, {
      method: "POST",
      body: new URLSearchParams({ client_id: env.IGDB_CLIENT_ID, client_secret: env.IGDB_CLIENT_SECRET, grant_type: "client_credentials" }),
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
  } catch {
    throw new Upstream(502, "upstream_unreachable");
  }
  if ([400, 401, 403].includes(res.status)) throw new Upstream(503, "upstream_refused");
  if (!res.ok) throw new Upstream(502, "upstream_failed");
  const got = await res.json().catch(() => null);
  if (!got || typeof got.access_token !== "string" || !got.access_token) throw new Upstream(502, "upstream_unreadable");
  const lasts = Number.isFinite(got.expires_in) ? got.expires_in - TOKEN_MARGIN : 0;
  await env.DB.prepare("INSERT OR REPLACE INTO igdb_token (id, token, expires_at) VALUES (1, ?, ?)").bind(got.access_token, now + lasts).run();
  return got.access_token;
}
