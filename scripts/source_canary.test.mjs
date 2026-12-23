import test from "node:test";
import assert from "node:assert/strict";
import { findSearchPath, runCanary, SOURCES } from "./source_canary.mjs";

const JPEG = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0]);
const json = (value) => () => new Response(JSON.stringify(value), { headers: { "content-type": "application/json" } });
const html = (value) => () => new Response(value, { headers: { "content-type": "text/html" } });

const GOOD = {
  hltbPage: html('<script src="/_next/static/chunks/other.js"></script><script src="/_next/static/chunks/_app-1.js"></script>'),
  hltbScript: html('fetch("/api/find/x",{method:"POST",headers:{}})'),
  hltbInit: json({ token: "t", hpKey: "k", hpVal: "v" }),
  hltbSearch: json({ data: [{ game_name: "Hades", comp_main: 80000, comp_plus: 170000, comp_100: 340000 }] }),
  appdetails: json({
    1145360: {
      success: true,
      data: {
        steam_appid: 1145360,
        type: "game",
        genres: [{ id: "1", description: "Action" }],
        categories: [{ id: 2, description: "Single-player" }],
        platforms: { windows: true, mac: true, linux: false },
        release_date: { coming_soon: false, date: "Sep 17, 2020" },
      },
    },
  }),
  cover: () => new Response(JPEG, { headers: { "content-type": "image/jpeg" } }),
  stores: json([{ storeID: "1", storeName: "Steam", isActive: 1 }]),
  lookup: json([{ gameID: "612" }]),
  prices: json({ 612: { info: { title: "Hades" }, cheapestPriceEver: { price: "9.99" }, deals: [{ storeID: "1", dealID: "a", price: "12.49", retailPrice: "24.99", savings: "50.0" }] } }),
  rates: json({ result: "success", rates: { EUR: 0.9 } }),
  gamepassPc: json([{ siglId: "cc7fc951", title: "Leaving soon" }, { id: "9NBLGGH4R315" }]),
  gamepassConsole: json([{ siglId: "393f05bf", title: "Leaving soon" }, { id: "9P4KMR76PLLQ" }]),
  gamepassProducts: json({
    Products: [
      {
        ProductId: "9NBLGGH4R315",
        LocalizedProperties: [{ ProductTitle: "Hades" }],
        DisplaySkuAvailabilities: [{ Availabilities: [{ Conditions: { EndDate: "2026-11-16T09:59:59.9999999Z" } }] }],
      },
    ],
  }),
};

function routeOf(url) {
  const { host, pathname, searchParams } = new URL(url);
  if (host === "howlongtobeat.com") {
    if (pathname === "/") return "hltbPage";
    if (pathname.endsWith(".js")) return "hltbScript";
    return pathname.endsWith("/init") ? "hltbInit" : "hltbSearch";
  }
  if (host === "store.steampowered.com") return "appdetails";
  if (host === "cdn.cloudflare.steamstatic.com") return "cover";
  if (host === "open.er-api.com") return "rates";
  if (host === "catalog.gamepass.com") return searchParams.get("id")?.startsWith("cc7fc951") ? "gamepassPc" : "gamepassConsole";
  if (host === "displaycatalog.mp.microsoft.com") return "gamepassProducts";
  if (pathname.endsWith("/stores")) return "stores";
  return searchParams.has("ids") ? "prices" : "lookup";
}

async function run(overrides = {}, options = {}) {
  const calls = [];
  const routes = { ...GOOD, ...overrides };
  const fetch = async (url, init) => {
    calls.push({ route: routeOf(url), url, init });
    return routes[routeOf(url)](init);
  };
  const outcome = await runCanary({ fetch, paceMs: 0, ...options });
  return { outcome, calls, failed: outcome.results.filter((r) => !r.ok) };
}

test("valid shapes pass, with one request per endpoint", async () => {
  const { outcome, calls } = await run();
  assert.equal(outcome.ok, true, JSON.stringify(outcome.results));
  assert.equal(outcome.results.length, SOURCES.length);
  assert.deepEqual(
    calls.map((c) => c.route),
    ["hltbPage", "hltbScript", "hltbInit", "hltbSearch", "appdetails", "cover", "stores", "lookup", "prices", "rates", "gamepassPc", "gamepassProducts"],
  );
});

test("the HowLongToBeat search uses the discovered path and the init token", async () => {
  const { calls, outcome } = await run();
  const search = calls.find((c) => c.route === "hltbSearch");
  assert.equal(search.url, "https://howlongtobeat.com/api/find/x");
  assert.equal(search.init.headers["x-auth-token"], "t");
  assert.equal(JSON.parse(search.init.body).k, "v");
  assert.equal(outcome.results[0].note, "search at api/find/x");
});

test("an undiscovered search path falls back to the static one, as the app does", async () => {
  const { calls, outcome } = await run({ hltbPage: html("<p>nothing</p>"), hltbInit: () => new Response("", { status: 404 }) });
  assert.equal(outcome.ok, true);
  assert.equal(calls.find((c) => c.route === "hltbSearch").url, "https://howlongtobeat.com/api/s/");
});

test("a bot check page is reported as blocked and nothing more is asked of the site", async () => {
  const { failed, calls } = await run({ hltbPage: html("<head><title>Client Challenge</title></head>") });
  assert.deepEqual(failed.map((r) => [r.source, r.kind]), [["hltb", "blocked"]]);
  assert.equal(calls.filter((c) => c.url.startsWith("https://howlongtobeat.com/")).length, 1);
});

test("findSearchPath reads only POST fetches", () => {
  assert.equal(findSearchPath('fetch("/api/error",{method:"POST"});fetch("/api/search/site?x=1", {method: "POST"})'), "api/search/site");
  assert.equal(findSearchPath('fetch("/api/other", {method: "GET"})'), null);
});

const BROKEN = [
  ["hltb", { hltbSearch: json({ data: [{ game_name: "Hades", main: 80000 }] }) }, /comp_main/],
  ["hltb", { hltbSearch: json({ games: [] }) }, /data array/],
  ["steam-appdetails", { appdetails: json({ 1145360: { success: false } }) }, /successful entry/],
  ["steam-appdetails", { appdetails: json(null) }, /not an object/],
  ["steam-cover", { cover: html("<html>moved</html>") }, /not an image/],
  ["steam-cover", { cover: () => new Response("x", { headers: { "content-type": "image/jpeg" } }) }, /not a JPEG/],
  ["cheapshark-stores", { stores: json([{ id: 1, name: "Steam" }]) }, /active store/],
  ["cheapshark-prices", { prices: json({ 612: { info: { title: "Hades" }, cheapestPriceEver: { price: "1" }, deals: [{ storeID: "1" }] } }) }, /dealID/],
  ["exchange-rates", { rates: json({ result: "error" }) }, /success/],
  ["exchange-rates", { rates: html("<html></html>") }, /JSON/],
  ["gamepass-products", { gamepassProducts: json({ Products: [] }) }, /ProductId/],
  ["gamepass-products", { gamepassProducts: json({ Products: [{ ProductId: "9NBLGGH4R315", LocalizedProperties: [{}] }] }) }, /ProductTitle/],
];

for (const [source, overrides, message] of BROKEN) {
  test(`${source} fails on a broken shape: ${message.source}`, async () => {
    const { outcome, failed } = await run(overrides);
    assert.equal(outcome.ok, false);
    assert.deepEqual(failed.map((r) => [r.source, r.kind]), [[source, "shape"]]);
    assert.match(failed[0].error, message);
  });
}

test("a failed lookup skips the prices request instead of guessing a gameID", async () => {
  const { failed, calls } = await run({ lookup: json([]) });
  assert.deepEqual(failed.map((r) => [r.source, r.kind]), [["cheapshark-lookup", "shape"], ["cheapshark-prices", "skipped"]]);
  assert.equal(calls.some((c) => c.route === "prices"), false);
});

test("a broken Game Pass list skips the products request", async () => {
  const { failed, calls } = await run({ gamepassPc: json({ not: "an array" }) });
  assert.deepEqual(failed.map((r) => [r.source, r.kind]), [["gamepass-leaving", "shape"], ["gamepass-products", "skipped"]]);
  assert.equal(calls.some((c) => c.route === "gamepassProducts"), false);
});

test("an empty Game Pass PC list falls back to the console list, and two empty lists still pass", async () => {
  const fallback = await run({
    gamepassPc: json([{ siglId: "cc7fc951", title: "Leaving soon" }]),
    gamepassProducts: json({
      Products: [
        {
          ProductId: "9P4KMR76PLLQ",
          LocalizedProperties: [{ ProductTitle: "Celeste" }],
          DisplaySkuAvailabilities: [{ Availabilities: [] }],
        },
      ],
    }),
  });
  assert.equal(fallback.outcome.ok, true, JSON.stringify(fallback.outcome.results));
  assert.ok(fallback.calls.some((c) => c.route === "gamepassConsole"));
  assert.match(fallback.calls.find((c) => c.route === "gamepassProducts").url, /bigIds=9P4KMR76PLLQ/);

  const bothEmpty = await run({
    gamepassPc: json([{ siglId: "cc7fc951", title: "Leaving soon" }]),
    gamepassConsole: json([{ siglId: "393f05bf", title: "Leaving soon" }]),
  });
  assert.equal(bothEmpty.outcome.ok, true, JSON.stringify(bothEmpty.outcome.results));
  assert.equal(bothEmpty.calls.some((c) => c.route === "gamepassProducts"), false);
});

test("HTTP errors, rate limits and network errors are told apart and never retried", async () => {
  const { failed, calls } = await run({
    appdetails: () => new Response("", { status: 429 }),
    cover: () => new Response("", { status: 404 }),
    rates: () => {
      throw new TypeError("fetch failed", { cause: { code: "ENOTFOUND" } });
    },
  });
  assert.deepEqual(failed.map((r) => r.kind), ["rate-limited", "http", "network"]);
  assert.equal(failed[2].error, "ENOTFOUND");
  assert.equal(calls.filter((c) => c.route === "appdetails").length, 1);
});

test("a source that never answers times out and the rest still run", async () => {
  const hang = (init) => new Promise((_, reject) => init.signal.addEventListener("abort", () => reject(init.signal.reason)));
  const { failed } = await run({ appdetails: hang }, { timeoutMs: 20 });
  assert.deepEqual(failed.map((r) => [r.source, r.kind]), [["steam-appdetails", "timeout"]]);
});
