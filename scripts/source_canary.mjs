#!/usr/bin/env node
import { pathToFileURL } from "node:url";

export const GAME = { appid: "1145360", name: "Hades" };
export const TIMEOUT_MS = 30_000;
export const PACE_MS = 600;
const MAX_SCRIPTS = 40;
const USER_AGENT = "source-canary/1";
const BROWSER_AGENT = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36";

const HLTB = "https://howlongtobeat.com/";
const STEAM_STORE = "https://store.steampowered.com";
const STEAM_CDN = "https://cdn.cloudflare.steamstatic.com";
const CHEAPSHARK = "https://www.cheapshark.com/api/1.0";
const RATES = "https://open.er-api.com/v6/latest/USD";

class Failure extends Error {
  constructor(kind, message) {
    super(message);
    this.kind = kind;
  }
}

function expect(condition, message) {
  if (!condition) throw new Failure("shape", message);
}

const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const isText = (v) => typeof v === "string" && v.trim() !== "";
const isAmount = (v) => (typeof v === "number" || isText(v)) && Number.isFinite(Number(v)) && Number(v) >= 0;
const isPositive = (v) => typeof v === "number" && v > 0;

async function request(ctx, url, { method = "GET", headers = {}, body } = {}) {
  const response = await ctx.fetch(url, { method, body, signal: ctx.signal, headers: { "user-agent": USER_AGENT, ...headers } });
  if (!response.ok) throw new Failure(response.status === 429 ? "rate-limited" : "http", `HTTP ${response.status} from ${new URL(url).pathname}`);
  return response;
}

async function json(ctx, url, options) {
  const text = await (await request(ctx, url, options)).text();
  try {
    return JSON.parse(text);
  } catch {
    throw new Failure("shape", `${new URL(url).pathname} did not answer with JSON`);
  }
}

export function findSearchPath(script) {
  const found = /fetch\s*\(\s*["']\/api\/([a-zA-Z0-9_/]+)[^"']*["']\s*,\s*\{[^}]*method:\s*["']POST["'][^}]*\}/is.exec(script);
  return found ? `api/${found[1].split("/")[0]}` : null;
}

async function discoverSearchPath(ctx, headers) {
  let html;
  try {
    html = await (await request(ctx, HLTB, { headers })).text();
  } catch (error) {
    if (ctx.signal.aborted) throw error;
    return null;
  }
  if (html.includes("<title>Client Challenge</title>")) throw new Failure("blocked", "bot check page instead of the home page");
  const sources = [...html.matchAll(/<script[^>]+src="([^"]*)"/g)].map((m) => m[1]);
  const ordered = new Set([...sources.filter((s) => s.includes("_app-")), ...sources]);
  for (const src of [...ordered].slice(0, MAX_SCRIPTS)) {
    try {
      const found = findSearchPath(await (await request(ctx, new URL(src, HLTB).href, { headers })).text());
      if (found) return found;
    } catch (error) {
      if (ctx.signal.aborted) throw error;
    }
  }
  return null;
}

function searchPayload(auth) {
  const payload = {
    searchType: "games",
    searchTerms: GAME.name.split(/\s+/),
    searchPage: 1,
    size: 20,
    searchOptions: {
      games: {
        userId: 0,
        platform: "",
        sortCategory: "popular",
        rangeCategory: "main",
        rangeTime: { min: 0, max: 0 },
        gameplay: { perspective: "", flow: "", genre: "", difficulty: "" },
        rangeYear: { max: "", min: "" },
        modifier: "",
      },
      users: { sortCategory: "postcount" },
      lists: { sortCategory: "follows" },
      filter: "",
      sort: 0,
      randomizer: 0,
    },
    useCache: true,
  };
  if (auth.key && auth.value) payload[auth.key] = auth.value;
  return payload;
}

async function checkHltb(ctx) {
  const headers = { "user-agent": BROWSER_AGENT, referer: HLTB };
  const path = await discoverSearchPath(ctx, headers);
  const auth = { token: "", key: "", value: "" };
  try {
    const init = await json(ctx, `${HLTB}${path ?? "api/s"}/init?t=${Date.now()}`, { headers });
    for (const [name, value] of Object.entries(init ?? {})) {
      if (name === "token") auth.token = typeof value === "string" ? value : "";
      const lower = name.toLowerCase();
      if (typeof value !== "string") continue;
      if (lower.includes("key")) auth.key = value;
      else if (lower.includes("val")) auth.value = value;
    }
  } catch (error) {
    if (ctx.signal.aborted) throw error;
  }
  const body = await json(ctx, `${HLTB}${path ?? "api/s/"}`, {
    method: "POST",
    body: JSON.stringify(searchPayload(auth)),
    headers: {
      ...headers,
      origin: HLTB,
      accept: "*/*",
      "content-type": "application/json",
      ...(auth.token || auth.key ? { "x-auth-token": auth.token, "x-hp-key": auth.key, "x-hp-val": auth.value } : {}),
    },
  });
  expect(Array.isArray(body?.data), "search answer has no data array");
  const hit = body.data.find((g) => typeof g?.game_name === "string" && g.game_name.toLowerCase() === GAME.name.toLowerCase());
  expect(hit, `no entry with game_name "${GAME.name}"`);
  for (const field of ["comp_main", "comp_plus", "comp_100"]) expect(isPositive(hit[field]), `${field} is not a positive number of seconds`);
  return path ? `search at ${path}` : "search path not discovered, static path answered";
}

async function checkSteamAppdetails(ctx) {
  const body = await json(ctx, `${STEAM_STORE}/api/appdetails?appids=${GAME.appid}&cc=us&l=en`);
  expect(isObject(body), "answer is not an object");
  const entries = Object.values(body);
  const entry = entries.find((v) => v?.data?.steam_appid === Number(GAME.appid)) ?? (entries.length === 1 ? entries[0] : undefined);
  expect(entry?.success === true, "no successful entry for the appid");
  const data = entry.data;
  expect(isText(data?.type), "data.type missing");
  expect(Array.isArray(data.genres) && data.genres.some((g) => isText(g?.description)), "data.genres[].description missing");
  expect(Array.isArray(data.categories) && data.categories.some((c) => Number.isInteger(c?.id)), "data.categories[].id missing");
  expect(isObject(data.platforms) && Object.values(data.platforms).includes(true), "data.platforms has no true flag");
  expect(typeof data.release_date?.coming_soon === "boolean" && isText(data.release_date.date), "data.release_date.date / coming_soon missing");
}

async function checkSteamCover(ctx) {
  const response = await request(ctx, `${STEAM_CDN}/steam/apps/${GAME.appid}/library_600x900.jpg`);
  const type = response.headers.get("content-type") ?? "";
  expect(type.startsWith("image/"), `content-type is "${type}", not an image`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  expect(bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff, "body is not a JPEG");
}

async function checkCheapSharkStores(ctx) {
  const body = await json(ctx, `${CHEAPSHARK}/stores`);
  expect(Array.isArray(body), "stores answer is not an array");
  expect(body.some((s) => s?.isActive === 1 && isText(s.storeID) && isText(s.storeName)), "no active store with storeID and storeName");
}

async function checkCheapSharkLookup(ctx) {
  const body = await json(ctx, `${CHEAPSHARK}/games?steamAppID=${GAME.appid}`);
  expect(Array.isArray(body) && isText(body[0]?.gameID), "first answer has no gameID");
  ctx.shared.gameId = body[0].gameID;
}

async function checkCheapSharkPrices(ctx) {
  const id = ctx.shared.gameId;
  if (!id) throw new Failure("skipped", "no gameID from the lookup");
  const body = await json(ctx, `${CHEAPSHARK}/games?ids=${encodeURIComponent(id)}`);
  const game = body?.[id];
  expect(isObject(game), "answer is not keyed by gameID");
  expect(isText(game.info?.title), "info.title missing");
  expect(isAmount(game.cheapestPriceEver?.price), "cheapestPriceEver.price missing");
  expect(Array.isArray(game.deals) && game.deals.length > 0, "deals is empty or missing");
  for (const deal of game.deals) {
    expect(isText(deal?.storeID) && isText(deal.dealID), "a deal has no storeID or dealID");
    expect(isAmount(deal.price) && isAmount(deal.retailPrice) && isAmount(deal.savings), "a deal has no price, retailPrice or savings");
  }
}

async function checkRates(ctx) {
  const body = await json(ctx, RATES);
  expect(body?.result === "success", 'result is not "success"');
  expect(isObject(body.rates) && isPositive(body.rates.EUR), "rates.EUR is not a positive number");
}

export const SOURCES = [
  { id: "hltb", run: checkHltb },
  { id: "steam-appdetails", run: checkSteamAppdetails },
  { id: "steam-cover", run: checkSteamCover },
  { id: "cheapshark-stores", run: checkCheapSharkStores },
  { id: "cheapshark-lookup", run: checkCheapSharkLookup, paced: true },
  { id: "cheapshark-prices", run: checkCheapSharkPrices, paced: true },
  { id: "exchange-rates", run: checkRates },
];

export async function runCanary({ fetch = globalThis.fetch, timeoutMs = TIMEOUT_MS, paceMs = PACE_MS } = {}) {
  const shared = {};
  const results = [];
  for (const { id, run, paced } of SOURCES) {
    if (paced) await new Promise((resolve) => setTimeout(resolve, paceMs));
    const timeout = new AbortController();
    const timer = setTimeout(() => timeout.abort(), timeoutMs);
    try {
      const note = await run({ fetch, shared, signal: timeout.signal });
      results.push({ source: id, ok: true, ...(note ? { note } : {}) });
    } catch (error) {
      const kind = timeout.signal.aborted ? "timeout" : error instanceof Failure ? error.kind : "network";
      const message = kind === "timeout" ? `no answer within ${timeoutMs} ms` : (error.cause?.code ?? error.message);
      results.push({ source: id, ok: false, kind, error: message });
    } finally {
      clearTimeout(timer);
    }
  }
  return { ok: results.every((r) => r.ok), game: GAME, results };
}

export function report(outcome) {
  return outcome.results.map((r) => (r.ok ? `ok    ${r.source}${r.note ? ` (${r.note})` : ""}` : `FAIL  ${r.source} [${r.kind}] ${r.error}`)).join("\n");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const outcome = await runCanary();
  console.log(process.argv.includes("--json") ? JSON.stringify(outcome, null, 2) : report(outcome));
  process.exitCode = outcome.ok ? 0 : 1;
}
