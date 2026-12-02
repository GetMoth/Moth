// CLI runner for scripts/visual/audit.js (the audit body lives there so the Playwright MCP can run it too).
//
//   (cd app && AUDIT_PORT=1421 ./node_modules/.bin/vite --config ../scripts/visual/vite.config.ts)   (in one terminal; fish: cd app first)
//   node scripts/visual/run.mjs --scenes tonight,year-* --sizes desktop,phone --json out.json [--shots dir] [--axe path/to/axe.min.js]
//
// On the NixOS dev box: `. scripts/visual/env.sh` then `env -u LD_LIBRARY_PATH node scripts/visual/run.mjs`. CHROMIUM_PATH overrides the browser binary.
// Needs the `playwright` package (not an app dependency: set PLAYWRIGHT_MODULE to its index.js) or run through the Playwright MCP.
import { readFileSync, realpathSync, writeFileSync } from "node:fs";

const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
};
const list = (v) => (v ? v.split(",") : null);

const pw = await import(process.env.PLAYWRIGHT_MODULE ?? "playwright");
const chromium = pw.chromium ?? pw.default.chromium;
const audit = (0, eval)(readFileSync(new URL("./audit.js", import.meta.url), "utf8"));

const base = (arg("base") ?? `http://127.0.0.1:${process.env.AUDIT_PORT ?? 1421}`).replace(/\/+$/, "");
const probe = await fetch(`${base}/@fs${realpathSync(new URL("../../app/index.html", import.meta.url))}`, { headers: { accept: "text/plain" } }).then((r) => r.status, () => 0);
if (probe !== 200 && !process.argv.includes("--list")) {
  console.error(`${base} is not serving this checkout's app/ (status ${probe}): start the audit server from this checkout's app/ and pass --base or AUDIT_PORT if it is not on 1421.`);
  process.exit(2);
}

const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROMIUM_PATH || undefined });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
const page = await ctx.newPage();
ctx.__auditOpts = { scenes: list(arg("scenes")), sizes: list(arg("sizes")), base, query: arg("query"), shots: arg("shots"), axe: arg("axe") ? readFileSync(arg("axe"), "utf8") : null, list: process.argv.includes("--list") };
for (const k of Object.keys(ctx.__auditOpts)) if (ctx.__auditOpts[k] == null || ctx.__auditOpts[k] === false) delete ctx.__auditOpts[k];

const rows = await audit(page);
await browser.close();
if (process.argv.includes("--list")) console.log(JSON.stringify(rows));
else {
  for (const r of rows) {
    console.log(`${r.size}\t${r.scene}\t${r.count ? r.count + " findings" : "clean"}`);
    for (const p of r.problems) console.log(`    ${p.check}\t${p.where}\t${p.detail}`);
  }
  if (arg("json")) writeFileSync(arg("json"), JSON.stringify(rows, null, 2));
  process.exitCode = rows.some((r) => r.count) ? 1 : 0;
}
