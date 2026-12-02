// CLI runner for scripts/perf/bench.js (the benchmark body lives there so the Playwright MCP can run it too).
//
//   node scripts/perf/run.mjs --scenes tonight,year-*,rewind-05 --throttles 1,4,6 --disable foil --json out.json
//
// Needs the `playwright` package (not an app dependency: install it somewhere and set PLAYWRIGHT_MODULE to its
// path, or run through the Playwright MCP instead; see docs/PERFORMANCE.md). Start `npm --prefix app run dev` first.
// Untested as a CLI: every number in docs/PERFORMANCE.md was produced through the MCP with the same bench.js.
import { readFileSync, writeFileSync } from "node:fs";

const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
};
const list = (v) => (v ? v.split(",") : null);

const pw = await import(process.env.PLAYWRIGHT_MODULE ?? "playwright");
const chromium = pw.chromium ?? pw.default.chromium;
const bench = (0, eval)(readFileSync(new URL("./bench.js", import.meta.url), "utf8"));

const browser = await chromium.launch({ headless: true });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
const page = await ctx.newPage();

// `--startup start|nav|library` runs startup.js instead (`--url`, `--throttles`, `--runs`, `--latency` pass through).
const startupMode = arg("startup");
if (startupMode) {
  const startup = (0, eval)(`(${readFileSync(new URL("./startup.js", import.meta.url), "utf8")})`);
  ctx.__startupOpts = { mode: startupMode, url: arg("url"), throttles: list(arg("throttles"))?.map(Number), runs: arg("runs") ? Number(arg("runs")) : undefined, latency: arg("latency") ? Number(arg("latency")) : undefined, games: list(arg("games"))?.map(Number) };
  for (const k of Object.keys(ctx.__startupOpts)) if (ctx.__startupOpts[k] == null) delete ctx.__startupOpts[k];
  const rows = await startup(page);
  await browser.close();
  for (const r of rows) console.log(JSON.stringify(r));
  const out = arg("json");
  if (out) writeFileSync(out, JSON.stringify(rows, null, 1));
  process.exit(0);
}
ctx.__perfOpts = {
  scenes: list(arg("scenes")),
  throttles: list(arg("throttles"))?.map(Number),
  motion: list(arg("motion")),
  disable: list(arg("disable")) ?? [],
  seconds: arg("seconds") ? Number(arg("seconds")) : undefined,
  dpr: arg("dpr") ? Number(arg("dpr")) : undefined,
  base: arg("base"),
  effects: arg("effects") === "app" ? "" : arg("effects"), // "app" leaves the app's own setting (Auto)
  governor: arg("governor") ? Number(arg("governor")) : undefined,
  list: process.argv.includes("--list"),
};
for (const k of Object.keys(ctx.__perfOpts)) if (ctx.__perfOpts[k] == null) delete ctx.__perfOpts[k];

const rows = await bench(page);
await browser.close();
if (process.argv.includes("--list")) {
  console.log(rows.join("\n"));
} else {
  for (const r of rows) {
    if (r.governor !== undefined) console.log(`${r.scene}\t${r.throttle}x\ttier ${r.governor}\tstored ${r.stored}`);
    else console.log(r.error ? `${r.scene} ${r.motion} ERROR ${r.error}` : `${r.scene}\t${r.motion}\t${r.throttle}x\tfps ${r.fps}\tp95 ${r.p95Ms}ms\tlong ${r.longTasks}\tbusy ${r.busyMsPerSec}ms/s`);
  }
  const out = arg("json");
  if (out) writeFileSync(out, JSON.stringify(rows, null, 1));
}
