const TOKEN_URL = "https://id.twitch.tv/oauth2/token";
const API = "https://api.igdb.com/v4";
const STEAM_SOURCE = 1;
const SEARCH_LIMIT = 10;
const BULK_MAX_SEARCHES = 8;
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

function steamKey(steam) {
  return `v2:steam:${steam}`;
}

function nameKey(game) {
  return `v2:name:${normalise(game.name)}|${game.search.toLowerCase()}`;
}

export async function lengths(env, { steam, name, search }, now) {
  if (steam) {
    const known = await cached(env, steamKey(steam), now, async () => {
      const game = parseSteam(await ask(env, "external_games", `fields game; where external_game_source = ${STEAM_SOURCE} & uid = "${steam}"; limit 1;`, now));
      return game === null ? null : { lengths: await times(env, game, now) };
    });
    if (known) return known;
  }
  return cached(env, nameKey({ name, search }), now, async () => {
    const game = parseSearch(await ask(env, "games", `search "${search}"; fields name,alternative_names.name; limit ${SEARCH_LIMIT};`, now), name);
    return { lengths: game === null ? null : await times(env, game, now) };
  });
}

export async function lengthsBulk(env, games, now) {
  const results = new Array(games.length).fill(null);
  const keys = new Set();
  for (const g of games) {
    if (g.steam) keys.add(steamKey(g.steam));
    keys.add(nameKey(g));
  }
  const cacheMap = await readCacheBatch(env.DB, [...keys], now);
  const writes = new Map();
  const queueWrite = (key, answer) => {
    cacheMap.set(key, answer);
    writes.set(key, { answer, expires: now + (answer && answer.lengths ? FOUND_FOR : MISSING_FOR) });
  };

  const steamMisses = [];
  const nameMisses = [];
  for (let i = 0; i < games.length; i++) {
    const g = games[i];
    if (g.steam) {
      const sk = steamKey(g.steam);
      if (cacheMap.has(sk)) {
        const hit = cacheMap.get(sk);
        if (hit !== null) {
          results[i] = hit;
          continue;
        }
      } else {
        steamMisses.push(i);
        continue;
      }
    }
    const nk = nameKey(g);
    if (cacheMap.has(nk)) results[i] = cacheMap.get(nk);
    else nameMisses.push(i);
  }

  let busy = false;
  let flushed = false;
  const flushWrites = async () => {
    if (flushed) return;
    flushed = true;
    await writeCacheBatch(env.DB, writes);
  };
  const finish = async () => {
    await flushWrites();
    if (busy) {
      if (results.some((r) => r !== null)) return { results, retry_after: 60 };
      throw new Upstream(429, "busy");
    }
    return { results };
  };

  try {
    const steamUids = [...new Set(steamMisses.map((i) => games[i].steam))];
    if (steamUids.length) {
      let extAnswer;
      try {
        const list = steamUids.map((u) => `"${u}"`).join(",");
        extAnswer = await ask(env, "external_games", `fields uid,game; where external_game_source = ${STEAM_SOURCE} & uid = (${list}); limit 500;`, now);
      } catch (e) {
        if (e instanceof Upstream && e.status === 429) {
          busy = true;
          return finish();
        }
        throw e;
      }
      const steamToGame = parseSteamBatch(extAnswer);
      const matchedUids = steamUids.filter((u) => steamToGame.has(u));
      const unmatchedUids = steamUids.filter((u) => !steamToGame.has(u));

      // Only negative-cache unmatched Steam UIDs when IGDB did not hit the 500-row response cap.
      if (extAnswer.length < 500) {
        for (const u of unmatchedUids) queueWrite(steamKey(u), null);
      }

      if (matchedUids.length) {
        const gameIds = [...new Set(matchedUids.map((u) => steamToGame.get(u)))];
        let ttbAnswer;
        try {
          ttbAnswer = await timesBatch(env, gameIds, now);
        } catch (e) {
          if (e instanceof Upstream && e.status === 429) {
            busy = true;
            for (const i of steamMisses) {
              if (!steamToGame.has(games[i].steam)) {
                const nk = nameKey(games[i]);
                if (cacheMap.has(nk)) results[i] = cacheMap.get(nk);
              }
            }
            return finish();
          }
          throw e;
        }
        for (const u of matchedUids) {
          queueWrite(steamKey(u), { lengths: parseTimes(ttbAnswer, steamToGame.get(u)) });
        }
      }

      for (const i of steamMisses) {
        const hit = cacheMap.get(steamKey(games[i].steam));
        if (hit !== null && hit !== undefined) {
          results[i] = hit;
        } else {
          const nk = nameKey(games[i]);
          if (cacheMap.has(nk)) results[i] = cacheMap.get(nk);
          else nameMisses.push(i);
        }
      }
    }

    const byNameKey = new Map();
    for (const i of nameMisses) {
      const nk = nameKey(games[i]);
      if (!byNameKey.has(nk)) byNameKey.set(nk, { game: games[i], indices: [] });
      byNameKey.get(nk).indices.push(i);
    }

    const matchedByName = [];
    for (const [nk, entry] of [...byNameKey].slice(0, BULK_MAX_SEARCHES)) {
      let searchAnswer;
      try {
        searchAnswer = await ask(env, "games", `search "${entry.game.search}"; fields name,alternative_names.name; limit ${SEARCH_LIMIT};`, now);
      } catch (e) {
        if (e instanceof Upstream && e.status === 429) {
          busy = true;
          break;
        }
        throw e;
      }
      const gameId = parseSearch(searchAnswer, entry.game.name);
      if (gameId === null) {
        const ans = { lengths: null };
        queueWrite(nk, ans);
        for (const i of entry.indices) results[i] = ans;
      } else {
        matchedByName.push({ nk, gameId, indices: entry.indices });
      }
    }

    if (matchedByName.length) {
      const gameIds = [...new Set(matchedByName.map((m) => m.gameId))];
      let ttbAnswer = null;
      try {
        ttbAnswer = await timesBatch(env, gameIds, now);
      } catch (e) {
        if (e instanceof Upstream && e.status === 429) busy = true;
        else throw e;
      }
      if (ttbAnswer !== null) {
        for (const m of matchedByName) {
          const ans = { lengths: parseTimes(ttbAnswer, m.gameId) };
          queueWrite(m.nk, ans);
          for (const i of m.indices) results[i] = ans;
        }
      }
    }

    return await finish();
  } finally {
    await flushWrites().catch(() => {});
  }
}

async function times(env, game, now) {
  return parseTimes(await ask(env, "game_time_to_beats", `fields game_id,hastily,normally,completely; where game_id = ${game}; limit 1;`, now), game);
}

async function timesBatch(env, gameIds, now) {
  return ask(env, "game_time_to_beats", `fields game_id,hastily,normally,completely; where game_id = (${gameIds.join(",")}); limit ${gameIds.length};`, now);
}

async function readCacheBatch(db, keys, now) {
  const map = new Map();
  if (!keys.length) return map;
  const placeholders = keys.map(() => "?").join(",");
  const { results } = await db
    .prepare(`SELECT key, answer FROM igdb_cache WHERE expires_at > ? AND key IN (${placeholders})`)
    .bind(now, ...keys)
    .all();
  for (const row of results) map.set(row.key, JSON.parse(row.answer));
  return map;
}

async function writeCacheBatch(db, writes) {
  if (!writes.size) return;
  const sql = "INSERT INTO igdb_cache (key, answer, expires_at) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET answer = excluded.answer, expires_at = excluded.expires_at";
  const stmts = [];
  for (const [key, { answer, expires }] of writes) {
    stmts.push(db.prepare(sql).bind(key, JSON.stringify(answer), expires));
  }
  await db.batch(stmts);
}

async function cached(env, key, now, find) {
  const row = await env.DB.prepare("SELECT answer FROM igdb_cache WHERE key = ? AND expires_at > ?").bind(key, now).first();
  if (row) return JSON.parse(row.answer);
  const answer = await find();
  await env.DB.prepare(
    "INSERT INTO igdb_cache (key, answer, expires_at) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET answer = excluded.answer, expires_at = excluded.expires_at",
  )
    .bind(key, JSON.stringify(answer), now + (answer && answer.lengths ? FOUND_FOR : MISSING_FOR))
    .run();
  return answer;
}

const isId = (v) => Number.isSafeInteger(v) && v >= 0;

export function parseSteam(answer) {
  const row = answer.find((r) => r && isId(r.game));
  return row ? row.game : null;
}

export function parseSteamBatch(answer) {
  const map = new Map();
  for (const r of answer) {
    if (r && typeof r.uid === "string" && isId(r.game) && !map.has(r.uid)) {
      map.set(r.uid, r.game);
    }
  }
  return map;
}

export function parseSearch(answer, query) {
  const rows = answer.filter((r) => r && isId(r.id));
  const pick = (list) => {
    const i = bestMatch(query, list.map(([, n]) => n));
    return i === null ? null : list[i][0];
  };
  const names = rows.filter((r) => typeof r.name === "string").map((r) => [r.id, r.name]);
  const byName = pick(names);
  if (byName !== null) return byName;
  const alternatives = rows.flatMap((r) => (Array.isArray(r.alternative_names) ? r.alternative_names : []).filter((a) => a && typeof a.name === "string").map((a) => [r.id, a.name]));
  return pick(alternatives);
}

export function parseTimes(answer, game) {
  const row = answer.find((r) => r && isId(r.game_id) && r.game_id === game);
  if (!row) return null;
  const hours = (field) => (typeof row[field] === "number" && Number.isFinite(row[field]) && row[field] > 0 ? round2(row[field] / 3600) : null);
  const lengths = { main: hours("hastily"), extra: hours("normally"), full: hours("completely") };
  return lengths.main !== null || lengths.extra !== null || lengths.full !== null ? lengths : null;
}

function round2(value) {
  const eighths = value * 8;
  if (!Number.isInteger(eighths) || eighths % 2 === 0) return Number(value.toFixed(2));
  const below = Math.floor(value * 100);
  return (below % 2 === 0 ? below : below + 1) / 100;
}

const EDITION_WORDS = new Set([
  "remastered", "remaster", "definitive", "edition", "goty", "deluxe", "complete", "enhanced", "ultimate", "anniversary", "gold", "standard", "legendary", "hd",
  "directors", "cut", "collection",
]);
const FILLER = new Set(["the", "a", "an", "of"]);
const ROMAN = new Map([["ii", "2"], ["iii", "3"], ["iv", "4"], ["v", "5"], ["vi", "6"], ["vii", "7"], ["viii", "8"], ["ix", "9"]]);
const MIN_SIMILARITY = 0.85;
const AMBIGUOUS_WITHIN = 0.05;

function words(name) {
  return name
    .toLowerCase()
    .replaceAll("&", " and ")
    .replaceAll("'s ", "s ")
    .replace(/[^\p{Alphabetic}\p{N}]/gu, " ")
    .split(" ")
    .filter(Boolean);
}

function withDigits(list) {
  return list.map((w, i) => (i > 0 && ROMAN.has(w) ? ROMAN.get(w) : w));
}

export function normalise(name) {
  return withDigits(words(name)).filter((w) => !FILLER.has(w)).join(" ");
}

function coreWords(name) {
  return new Set(withDigits(words(name)).filter((w) => !FILLER.has(w) && !EDITION_WORDS.has(w) && w !== "and"));
}

function similarity(a, b) {
  if (!a.size || !b.size) return 0;
  const shared = [...a].filter((w) => b.has(w)).length;
  return shared / (a.size + b.size - shared);
}

function score(query, candidate) {
  const q = normalise(query);
  const c = normalise(candidate);
  if (!q || !c) return null;
  if (q === c) return 3;
  const qw = coreWords(query);
  const cw = coreWords(candidate);
  if (!qw.size) return null;
  if (qw.size === cw.size && [...qw].every((w) => cw.has(w))) return 2;
  const s = similarity(qw, cw);
  return s >= MIN_SIMILARITY && qw.size >= 2 && cw.size >= 2 ? s : null;
}

export function bestMatch(query, candidates) {
  const scored = candidates.map((c, i) => [i, score(query, c)]).filter(([, s]) => s !== null);
  scored.sort((a, b) => b[1] - a[1] || a[0] - b[0]);
  if (!scored.length) return null;
  const [bestIndex, best] = scored[0];
  const runnerUp = scored.length > 1 ? scored[1][1] : null;
  const tied = runnerUp !== null && (runnerUp >= best || (best < 2 && best - runnerUp < AMBIGUOUS_WITHIN));
  return tied ? null : bestIndex;
}

const clientId = (env) => String(env.IGDB_CLIENT_ID).trim();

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
      headers: { "client-id": clientId(env), authorization: `Bearer ${bearer}`, accept: "application/json", "content-type": "text/plain" },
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
      body: new URLSearchParams({ client_id: clientId(env), client_secret: String(env.IGDB_CLIENT_SECRET).trim(), grant_type: "client_credentials" }),
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
  } catch {
    throw new Upstream(502, "upstream_unreachable");
  }
  if ([400, 401, 403].includes(res.status)) {
    console.error("twitch_token_refused", res.status, (await res.text().catch(() => "")).slice(0, 200));
    throw new Upstream(503, "upstream_refused");
  }
  if (!res.ok) throw new Upstream(502, "upstream_failed");
  const got = await res.json().catch(() => null);
  if (!got || typeof got.access_token !== "string" || !got.access_token) throw new Upstream(502, "upstream_unreadable");
  const lasts = Number.isFinite(got.expires_in) ? got.expires_in - TOKEN_MARGIN : 0;
  await env.DB.prepare("INSERT OR REPLACE INTO igdb_token (id, token, expires_at) VALUES (1, ?, ?)").bind(got.access_token, now + lasts).run();
  return got.access_token;
}
