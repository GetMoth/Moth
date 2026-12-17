import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import worker from "../src/index.js";

const SCHEMA = readFileSync(new URL("../schema.sql", import.meta.url), "utf8");
const IP = "203.0.113.77";
const MANIFEST = '{"version":"0.1.4"}';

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
  const objects = { "v1/manifest.json": MANIFEST, "v1/manifest.json.sig": "c2ln" };
  return {
    DB: d1(),
    IP_SALT: "salt",
    UPDATES: { get: async (key) => (key in objects ? { body: objects[key], httpMetadata: { contentType: "text/plain" } } : null) },
    ...extra,
  };
}

async function get(e, path, { host = "updates.getmoth.app", ua = "Moth/0.1.4", ip = IP } = {}) {
  const pending = [];
  const headers = { "cf-connecting-ip": ip };
  if (ua) headers["user-agent"] = ua;
  const res = await worker.fetch(new Request(`https://${host}${path}`, { headers }), e, { waitUntil: (p) => pending.push(p) });
  await Promise.all(pending);
  return res;
}

const rows = (e) => e.DB.raw.prepare("SELECT * FROM active_daily ORDER BY platform, version").all().map((r) => ({ ...r }));
const FLAGS = "p=deb&d=1&w=1&m=0&n=0&g=2";

test("a valid check adds its flags to the day's row and a second one adds to the same row", async () => {
  const e = env();
  const first = await get(e, `/v1/manifest.json?${FLAGS}`);
  assert.equal(first.status, 200);
  assert.equal(await first.text(), MANIFEST);
  assert.equal(first.headers.get("content-type"), "application/json");
  assert.equal(first.headers.get("cache-control"), "public, max-age=300");
  assert.equal((await get(e, "/v1/count?p=deb&d=0&w=0&m=0&n=0&g=0")).status, 204);
  await get(e, "/v1/count?p=android&d=1&w=1&m=1&n=1&g=1", { ip: "203.0.113.78" });
  const day = new Date().toISOString().slice(0, 10);
  assert.deepEqual(rows(e), [
    { day, platform: "android", version: "0.1.4", checks: 1, day_first: 1, week_first: 1, month_first: 1, new_installs: 1, people_share: 1 },
    { day, platform: "deb", version: "0.1.4", checks: 2, day_first: 1, week_first: 1, month_first: 0, new_installs: 0, people_share: 0.5 },
  ]);
});

test("a manifest request with no count parameters is an unknown-platform check only below 0.1.4", async () => {
  const e = env();
  await get(e, "/v1/manifest.json", { ua: "Moth/0.1.4" });
  await get(e, "/v1/manifest.json", { ua: "Moth/0.2.0" });
  assert.deepEqual(rows(e), []);
  assert.equal((await get(e, "/v1/manifest.json", { ua: "Moth/0.1.3" })).status, 200);
  assert.equal((await get(e, "/v1/count", { ua: "Moth/0.1.3" })).status, 204);
  const [row, ...rest] = rows(e);
  assert.equal(rest.length, 0);
  assert.deepEqual({ ...row, day: "" }, { day: "", platform: "unknown", version: "0.1.3", checks: 1, day_first: 0, week_first: 0, month_first: 0, new_installs: 0, people_share: 0 });
});

test("anything off is served but not counted", async () => {
  const e = env();
  const cases = [
    ["/v1/manifest.json?p=bsd&d=1&w=1&m=1&n=1&g=1"],
    ["/v1/manifest.json?p=deb&d=2&w=1&m=1&n=1&g=1"],
    ["/v1/manifest.json?p=deb&d=1&w=1&m=1&n=1&g=6"],
    ["/v1/manifest.json?p=deb&d=1&w=1&m=1&n=1&g=-1"],
    ["/v1/manifest.json?p=deb&d=1&w=0&m=1&n=1&g=1"],
    ["/v1/manifest.json?p=deb&d=1&w=1&m=1&n=1"],
    ["/v1/manifest.json?p=deb"],
    ["/v1/count"],
    [`/v1/manifest.json?${FLAGS}`, { ua: "Mozilla/5.0" }],
    [`/v1/manifest.json?${FLAGS}`, { ua: "Moth/0.1" }],
    [`/v1/manifest.json?${FLAGS}`, { ua: "Moth/0.1.4 extra" }],
    [`/v1/manifest.json?${FLAGS}`, { ua: "" }],
    ["/v1/manifest.json", { ua: "curl/8.0" }],
  ];
  for (const [path, opts] of cases) {
    const res = await get(e, path, opts);
    assert.ok(res.status === 200 || res.status === 204, `${path} ${res.status}`);
  }
  assert.deepEqual(rows(e), []);
});

test("the signature and other paths are never counted", async () => {
  const e = env();
  const sig = await get(e, "/v1/manifest.json.sig");
  assert.equal(await sig.text(), "c2ln");
  assert.equal(sig.headers.get("content-type"), "text/plain");
  const bare = env({ UPDATES: { get: async () => ({ body: "c2ln" }) } });
  assert.equal((await get(bare, "/v1/manifest.json.sig")).headers.get("content-type"), "text/plain");
  assert.equal((await get(e, "/v1/other")).status, 404);
  assert.equal((await get(e, "/releases/x")).status, 404);
  assert.deepEqual(rows(e), []);
  const missing = env({ UPDATES: { get: async () => null } });
  assert.equal((await get(missing, `/v1/manifest.json?${FLAGS}`)).status, 404);
  assert.deepEqual(rows(missing), []);
});

test("one address is counted 20 times an hour, the 21st is served and not counted", async () => {
  const e = env();
  for (let i = 0; i < 21; i++) assert.equal((await get(e, `/v1/manifest.json?${FLAGS}`)).status, 200);
  assert.equal(rows(e)[0].checks, 20);
  await get(e, `/v1/manifest.json?${FLAGS}`, { ip: "203.0.113.99" });
  assert.equal(rows(e)[0].checks, 21);
});

test("the manifest is still served when counting fails", async () => {
  const logged = [];
  const saved = console.error;
  console.error = (...a) => logged.push(a.map(String).join(" "));
  try {
    const e = env({ DB: { prepare: () => { throw new Error(`boom ${IP}`); } } });
    const res = await get(e, `/v1/manifest.json?${FLAGS}`);
    assert.equal(res.status, 200);
    assert.equal(await res.text(), MANIFEST);
    assert.equal((await get(e, `/v1/count?${FLAGS}`)).status, 204);
    assert.deepEqual(logged, ["count_failed", "count_failed"]);
  } finally {
    console.error = saved;
  }
});

test("no stored value contains an address", async () => {
  const e = env();
  await get(e, `/v1/manifest.json?${FLAGS}`, { ip: "2001:db8:1:2:3:4:5:6" });
  await get(e, `/v1/manifest.json?${FLAGS}`);
  const stored = JSON.stringify([...e.DB.raw.prepare("SELECT * FROM active_daily").all(), ...e.DB.raw.prepare("SELECT * FROM rate").all()]);
  assert.ok(!stored.includes("203.0.113") && !stored.includes("2001:db8"), stored);
});

test("the reports host does not serve the update routes", async () => {
  const e = env();
  assert.equal((await get(e, "/v1/count", { host: "reports.getmoth.app" })).status, 404);
  assert.equal((await get(e, "/v1/manifest.json", { host: "reports.getmoth.app" })).status, 404);
  assert.deepEqual(await (await get(e, "/health", { host: "reports.getmoth.app" })).json(), { ok: true });
  assert.deepEqual(rows(e), []);
});
