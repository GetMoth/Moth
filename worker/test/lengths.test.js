import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import worker from "../src/index.js";
import { bestMatch, normalise, parseSearch, parseSteam, parseTimes } from "../src/igdb.js";
import { searchName } from "../src/validate.js";

const SCHEMA = readFileSync(new URL("../schema.sql", import.meta.url), "utf8");
const IP = "203.0.113.77";

function d1() {
  const db = new DatabaseSync(":memory:");
  db.exec(SCHEMA);
  const statement = (sql, args = []) => ({
    bind: (...a) => statement(sql, a),
    first: async () => db.prepare(sql).get(...args) ?? null,
    run: async () => ({ meta: { changes: Number(db.prepare(sql).run(...args).changes) } }),
    all: async () => ({ results: db.prepare(sql).all(...args) }),
  });
  return { prepare: (sql) => statement(sql), batch: async (list) => Promise.all(list.map((s) => s.run())), raw: db };
}

function env(extra = {}) {
  return { DB: d1(), IP_SALT: "salt", IGDB_CLIENT_ID: "cid", IGDB_CLIENT_SECRET: "secret", ...extra };
}

function igdb(answers) {
  const calls = [];
  globalThis.fetch = async (url, init) => {
    const path = new URL(url).pathname;
    calls.push({ path, body: String(init.body), auth: init.headers && init.headers.authorization });
    const [status, body] = answers(path, calls);
    return new Response(JSON.stringify(body), { status });
  };
  return calls;
}

const normal = (path, calls) => {
  if (path === "/oauth2/token") return [200, { access_token: `tok${calls.filter((c) => c.path === path).length}`, expires_in: 5000000 }];
  if (path === "/v4/external_games") return [200, [{ id: 1, game: 113112 }]];
  if (path === "/v4/games") return [200, [{ id: 26226, name: "Celeste" }, { id: 5, name: "Celeste Classic" }]];
  if (path === "/v4/game_time_to_beats") return [200, [{ game_id: 26226, hastily: 36000 }]];
  return [404, {}];
};

const ask = (e, body, headers = {}) => {
  const text = typeof body === "string" ? body : JSON.stringify(body);
  return worker.fetch(
    new Request("https://reports.getmoth.app/v1/lengths", {
      method: "POST",
      headers: { "content-type": "application/json", "content-length": String(new TextEncoder().encode(text).length), "cf-connecting-ip": IP, ...headers },
      body: text,
    }),
    e,
  );
};

test("a client ID and secret stored with spaces or a newline still sign in", async () => {
  const calls = igdb(normal);
  const res = await ask(env({ IGDB_CLIENT_ID: " cid\n", IGDB_CLIENT_SECRET: "secret\n" }), { name: "Celeste" });
  assert.equal(res.status, 200);
  assert.equal(calls[0].body, "client_id=cid&client_secret=secret&grant_type=client_credentials");
});

test("a miss asks IGDB once, answers only the matched game's lengths, and a hit asks nothing", async () => {
  const e = env();
  const calls = igdb(normal);
  const first = await ask(e, { name: "Celeste" });
  assert.equal(first.status, 200);
  assert.deepEqual(await first.json(), { lengths: { main: 10, extra: null, full: null } });
  assert.deepEqual(calls.map((c) => c.path), ["/oauth2/token", "/v4/games", "/v4/game_time_to_beats"]);
  assert.equal(calls[1].body, 'search "Celeste"; fields name,alternative_names.name; limit 10;');
  assert.equal(calls[2].body, "fields game_id,hastily,normally,completely; where game_id = 26226; limit 1;");
  const again = await ask(e, { name: "  CELESTE " });
  assert.deepEqual(await again.json(), { lengths: { main: 10, extra: null, full: null } });
  assert.equal(calls.length, 3, "the second ask is answered from the cache");
  const stored = JSON.stringify(e.DB.raw.prepare("SELECT answer FROM igdb_cache").all());
  assert.ok(!stored.includes("26226") && !stored.includes("Celeste") && !stored.includes("36000"), stored);

  const steam = await (await ask(e, { steam: "620", name: "Portal 2" })).json();
  assert.deepEqual(steam, { lengths: null }, "the Steam game has no times");
  assert.deepEqual(calls.slice(3).map((c) => c.path), ["/v4/external_games", "/v4/game_time_to_beats"], "a Steam hit skips the search");
  assert.equal(calls[3].body, 'fields game; where external_game_source = 1 & uid = "620"; limit 1;');
  assert.equal(calls[4].body, "fields game_id,hastily,normally,completely; where game_id = 113112; limit 1;");
});

test("a Steam appid IGDB does not know falls back to the name", async () => {
  const e = env();
  const calls = igdb((p, c) => (p === "/v4/external_games" ? [200, []] : normal(p, c)));
  assert.deepEqual(await (await ask(e, { steam: "504230", name: "Celeste" })).json(), { lengths: { main: 10, extra: null, full: null } });
  assert.deepEqual(calls.map((c) => c.path), ["/oauth2/token", "/v4/external_games", "/v4/games", "/v4/game_time_to_beats"]);
});

test("a game IGDB does not know is remembered for a shorter time", async () => {
  const e = env();
  igdb((p, c) => (p === "/v4/games" ? [200, []] : normal(p, c)));
  assert.deepEqual(await (await ask(e, { name: "Nothing Here" })).json(), { lengths: null });
  const row = e.DB.raw.prepare("SELECT expires_at FROM igdb_cache WHERE key = 'v2:name:nothing here|nothing here'").get();
  const days = (row.expires_at - Date.now() / 1000) / 86400;
  assert.ok(days > 6.9 && days <= 7, String(days));
});

test("the shared match cases hold, as in moth-core", () => {
  const cases = JSON.parse(readFileSync(new URL("../../moth-core/testdata/name_match_cases.json", import.meta.url), "utf8"));
  for (const c of cases.best_match) assert.equal(bestMatch(c.query, c.candidates), c.expected, JSON.stringify(c));
  for (const [name, expected] of cases.normalise) assert.equal(normalise(name), expected, name);
  for (const c of cases.search_body) {
    const search = searchName(c.name);
    assert.equal(search ? `search "${search}"; fields name,alternative_names.name; limit 10;` : null, c.body, JSON.stringify(c));
  }
  for (const c of cases.parse_steam) assert.equal(parseSteam(c.answer), c.expected, JSON.stringify(c));
  for (const c of cases.parse_search) assert.equal(parseSearch(c.answer, c.query), c.expected, JSON.stringify(c));
  for (const c of cases.parse_times) assert.deepEqual(parseTimes(c.answer, c.game), c.expected, JSON.stringify(c));
});

test("a refused token is renewed once and the call repeated", async () => {
  const e = env();
  const calls = igdb((p, c) => (p === "/v4/games" && c.filter((x) => x.path === p).length === 1 ? [401, {}] : normal(p, c)));
  const res = await ask(e, { name: "Celeste" });
  assert.equal(res.status, 200);
  assert.equal(calls.filter((c) => c.path === "/oauth2/token").length, 2);
  assert.equal(calls.at(-1).auth, "Bearer tok2");
  assert.equal(e.DB.raw.prepare("SELECT token FROM igdb_token").get().token, "tok2");
});

test("IGDB's 429 is ours, with Retry-After", async () => {
  igdb((p, c) => (p === "/v4/games" ? [429, {}] : normal(p, c)));
  const res = await ask(env(), { name: "Celeste" });
  assert.equal(res.status, 429);
  assert.equal(res.headers.get("retry-after"), "60");
  assert.deepEqual(await res.json(), { error: "busy" });
});

test("missing secrets answer 503 and send nothing", async () => {
  const calls = igdb(normal);
  for (const missing of ["IGDB_CLIENT_ID", "IGDB_CLIENT_SECRET", "IP_SALT"]) {
    const res = await ask(env({ [missing]: undefined }), { name: "Celeste" });
    assert.equal(res.status, 503, missing);
    assert.deepEqual(await res.json(), { error: "not_configured" });
  }
  assert.equal(calls.length, 0);
});

test("bad bodies are refused before IGDB is asked", async () => {
  const calls = igdb(normal);
  const e = env();
  assert.equal((await ask(e, "{nope")).status, 400);
  assert.equal((await ask(e, [1])).status, 422);
  assert.equal((await ask(e, { name: "" })).status, 422);
  assert.equal((await ask(e, { name: '""' })).status, 422);
  assert.equal((await ask(e, { name: "x".repeat(201) })).status, 422);
  assert.equal((await ask(e, { name: "Hades", steam: "local:1" })).status, 422);
  assert.equal((await ask(e, { name: "Hades", steam: 620 })).status, 422);
  assert.equal((await ask(e, { name: "Hades" }, { "content-type": "text/plain" })).status, 415);
  assert.equal((await ask(e, { name: "x".repeat(5000) })).status, 413);
  const get = await worker.fetch(new Request("https://reports.getmoth.app/v1/lengths"), e);
  assert.equal(get.status, 405);
  assert.equal(calls.length, 0);
});

test("one address is held to its hourly limit", async () => {
  igdb(normal);
  const e = env({ LENGTHS_IP_LIMIT_PER_HOUR: "2" });
  for (let i = 0; i < 2; i++) assert.equal((await ask(e, { name: "Celeste" })).status, 200);
  const third = await ask(e, { name: "Celeste" });
  assert.equal(third.status, 429);
  assert.equal(third.headers.get("retry-after"), "3600");
});

test("nothing that identifies a person is logged or stored", async () => {
  const logged = [];
  const saved = { log: console.log, error: console.error, warn: console.warn, info: console.info };
  for (const k of Object.keys(saved)) console[k] = (...a) => logged.push(a.map(String).join(" "));
  try {
    const e = env();
    igdb((p, c) => (p === "/v4/game_time_to_beats" ? [500, {}] : normal(p, c)));
    assert.equal((await ask(e, { name: "Secret Game", steam: "9999" })).status, 502);
    igdb(normal);
    assert.equal((await ask(e, { name: "Secret Game" })).status, 200);
    for (const line of logged) assert.ok(!line.includes(IP) && !/secret game|9999/i.test(line), line);
    const rows = JSON.stringify(e.DB.raw.prepare("SELECT key FROM rate UNION ALL SELECT key FROM igdb_cache").all());
    assert.ok(!rows.includes(IP) && !rows.includes("203.0.113"), rows);
  } finally {
    Object.assign(console, saved);
  }
});

test("health and the report route answer as before", async () => {
  const e = env();
  assert.deepEqual(await (await worker.fetch(new Request("https://reports.getmoth.app/health"), e)).json(), { ok: true });
  assert.equal((await worker.fetch(new Request("https://reports.getmoth.app/v1/report"), e)).status, 405);
  assert.equal((await worker.fetch(new Request("https://reports.getmoth.app/v1/other"), e)).status, 404);
});

const askBulk = (e, body, headers = {}) => {
  const text = typeof body === "string" ? body : JSON.stringify(body);
  return worker.fetch(
    new Request("https://reports.getmoth.app/v1/lengths/bulk", {
      method: "POST",
      headers: { "content-type": "application/json", "content-length": String(new TextEncoder().encode(text).length), "cf-connecting-ip": IP, ...headers },
      body: text,
    }),
    e,
  );
};

test("bulk batches Steam external_games and game_time_to_beats, shares D1 cache with single, and stores only lengths", async () => {
  const e = env();
  const calls = igdb((path, list) => {
    if (path === "/oauth2/token") return [200, { access_token: `tok${list.length}`, expires_in: 5000000 }];
    if (path === "/v4/external_games") {
      return [
        200,
        [
          { id: 1, uid: "1145360", game: 113112 },
          { id: 2, uid: "620", game: 72 },
        ],
      ];
    }
    if (path === "/v4/games") return [200, [{ id: 26226, name: "Celeste" }]];
    if (path === "/v4/game_time_to_beats") {
      return [
        200,
        [
          { game_id: 113112, hastily: 79200, normally: 108000, completely: 216000 },
          { game_id: 26226, hastily: 36000 },
        ],
      ];
    }
    return [404, {}];
  });

  const res = await askBulk(e, {
    games: [
      { name: "Hades", steam: "1145360" },
      { name: "Portal 2", steam: "620" },
      { name: "Celeste", steam: "504230" }, // Steam miss -> falls back to name
    ],
  });
  assert.equal(res.status, 200);
  assert.deepEqual(await res.json(), {
    results: [
      { lengths: { main: 22, extra: 30, full: 60 } },
      { lengths: null },
      { lengths: { main: 10, extra: null, full: null } },
    ],
  });
  assert.equal(calls.filter((c) => c.path === "/v4/external_games").length, 1, "all Steam UIDs fetched in one external_games call");
  assert.equal(calls.filter((c) => c.path === "/v4/games").length, 1, "only Steam miss fell back to name search");

  // Second bulk call and single call both hit D1 cache with zero upstream requests.
  const countBefore = calls.length;
  const again = await askBulk(e, {
    games: [
      { name: "Hades", steam: "1145360" },
      { name: "Celeste" },
    ],
  });
  assert.equal(again.status, 200);
  assert.deepEqual(await again.json(), {
    results: [{ lengths: { main: 22, extra: 30, full: 60 } }, { lengths: { main: 10, extra: null, full: null } }],
  });
  const single = await ask(e, { name: "Hades", steam: "1145360" });
  assert.deepEqual(await single.json(), { lengths: { main: 22, extra: 30, full: 60 } });
  assert.equal(calls.length, countBefore, "all cached entries reused without calling IGDB");

  const stored = JSON.stringify(e.DB.raw.prepare("SELECT answer FROM igdb_cache").all());
  assert.ok(!stored.includes("113112") && !stored.includes("26226") && !stored.includes("Hades") && !stored.includes("79200"), stored);
});

test("bulk returns partial results with retry_after on mid-batch 429 and HTTP 429 when zero resolved", async () => {
  const e = env();
  // Seed one cached game first.
  igdb(normal);
  assert.equal((await ask(e, { name: "Celeste" })).status, 200);

  // Now IGDB returns 429 on every new lookup.
  igdb((p, c) => (p === "/oauth2/token" ? normal(p, c) : [429, {}]));
  const partial = await askBulk(e, {
    games: [{ name: "Celeste" }, { name: "Unknown New Game" }],
  });
  assert.equal(partial.status, 200);
  assert.deepEqual(await partial.json(), {
    results: [{ lengths: { main: 10, extra: null, full: null } }, null],
    retry_after: 60,
  });

  // Zero cached games + 429 -> HTTP 429 with Retry-After.
  const allBusy = await askBulk(e, { games: [{ name: "Another Uncached Game" }] });
  assert.equal(allBusy.status, 429);
  assert.equal(allBusy.headers.get("retry-after"), "60");
  assert.deepEqual(await allBusy.json(), { error: "busy" });
});

test("bulk validates array bounds and items before asking IGDB", async () => {
  const calls = igdb(normal);
  const e = env();
  assert.equal((await askBulk(e, "{bad")).status, 400);
  assert.equal((await askBulk(e, { games: [] })).status, 422);
  assert.equal((await askBulk(e, { games: Array.from({ length: 26 }, (_, i) => ({ name: `G${i}` })) })).status, 422);
  assert.equal((await askBulk(e, { games: [{ name: "Hades", steam: "bad" }] })).status, 422);
  assert.equal((await askBulk(e, { games: [{ name: "" }] })).status, 422);
  assert.equal((await askBulk(e, "x".repeat(33000))).status, 413);
  assert.equal((await worker.fetch(new Request("https://reports.getmoth.app/v1/lengths/bulk"), e)).status, 405);
  assert.equal(calls.length, 0);
});

test("bulk charges games.length against the hourly IP rate limit", async () => {
  igdb(normal);
  const e = env({ LENGTHS_IP_LIMIT_PER_HOUR: "3" });
  const first = await askBulk(e, { games: [{ name: "Celeste" }, { name: "Hades" }] });
  assert.equal(first.status, 200);
  const second = await askBulk(e, { games: [{ name: "Celeste" }, { name: "Hades" }] });
  assert.equal(second.status, 429);
  assert.equal(second.headers.get("retry-after"), "3600");
});

test("bulk searches at most 8 names within a free Worker's 50 queries, and a busy IGDB keeps what was matched", async () => {
  const games = Array.from({ length: 25 }, (_, i) => ({ name: `Zeta ${String.fromCharCode(97 + i)}quux` }));
  const upstream = (searches) => (path, calls) => {
    const { body } = calls.at(-1);
    if (path === "/oauth2/token") return [200, { access_token: "tok", expires_in: 5000000 }];
    if (path === "/v4/games") {
      if (calls.filter((c) => c.path === path).length > searches) return [429, {}];
      const name = /search "([^"]+)"/.exec(body)[1];
      return [200, [{ id: 100 + games.findIndex((g) => g.name === name), name }]];
    }
    return [200, [...body.matchAll(/\d+/g)].map(([id]) => ({ game_id: Number(id), hastily: 36000 }))];
  };
  const answered = async (res) => (await res.json()).results.filter(Boolean).length;

  const e = env();
  let queries = 0;
  const { prepare } = e.DB;
  e.DB.prepare = (sql) => (queries++, prepare(sql));
  const calls = igdb(upstream(Infinity));
  assert.equal(await answered(await askBulk(e, { games })), 8);
  assert.equal(calls.filter((c) => c.path === "/v4/games").length, 8);
  assert.ok(queries <= 50, `${queries} queries`);

  const busy = env();
  igdb(upstream(3));
  const res = await askBulk(busy, { games });
  const body = await res.json();
  assert.equal(body.results.filter(Boolean).length, 3);
  assert.equal(body.retry_after, 60);
  assert.equal(busy.DB.raw.prepare("SELECT count(*) AS n FROM igdb_cache").get().n, 3);
});
