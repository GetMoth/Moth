#!/usr/bin/env node
// Report-only: lists translation entries whose English text no longer appears in the source.
// English text is the key, so a copy edit leaves the old text behind in every catalogue. Always exits 0.
// The key lists (rust_keys.json, ui_keys.json) hold only the texts the extractors found, so an entry also
// counts as live when its text, or every fixed piece around its {} slots, is a string in a .rs/.ts/.tsx file.
// A text built from pieces at run time can show up here although it is in use: treat the list as candidates.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, dirname, extname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const i18n = join(root, "moth-core/src/i18n");
const read = (p) => JSON.parse(readFileSync(p, "utf8"));
const listed = new Set([...read(join(i18n, "rust_keys.json")).map((k) => k.key), ...read(join(i18n, "ui_keys.json"))]);

const SKIP = new Set(["node_modules", "target", "catalogues", "fixtures", "bindings", "gen", "dist"]);
const parts = [];
(function walk(dir) {
  for (const name of readdirSync(dir)) {
    if (SKIP.has(name)) continue;
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p);
    else if ([".rs", ".ts", ".tsx"].includes(extname(name)) && name !== "rust_keys.json") parts.push(readFileSync(p, "utf8"));
  }
})(join(root, "moth-core/src"));
for (const d of ["src-tauri/src", "app/src"]) (function walk(dir) {
  for (const name of readdirSync(dir)) {
    if (SKIP.has(name)) continue;
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p);
    else if ([".rs", ".ts", ".tsx"].includes(extname(name))) parts.push(readFileSync(p, "utf8"));
  }
})(join(root, d));
const corpus = parts.join("\n").replace(/\\(["'])/g, "$1").replace(/\\n/g, "\n").replace(/\\\n\s*/g, "");

const baseOf = (key) => key.replace(/\|[a-z]+$/, "");
const cache = new Map();
function live(key) {
  const k = baseOf(key);
  if (!cache.has(k)) cache.set(k, check(k));
  return cache.get(k);
}
function check(k) {
  if (listed.has(k) || corpus.includes(k)) return true;
  const pieces = k.split(/\{\d*\}/).filter((p) => p.trim().length >= 3);
  return pieces.length > 0 && pieces.every((p) => corpus.includes(p));
}

const report = [];
for (const dir of ["catalogues", "catalogues/ui"]) {
  const folder = join(i18n, dir);
  for (const file of readdirSync(folder).filter((f) => f.endsWith(".json")).sort()) {
    const keys = Object.keys(read(join(folder, file)));
    report.push({ file: `${dir}/${file}`, total: keys.length, orphans: keys.filter((k) => !live(k)) });
  }
}

const withOrphans = report.filter((r) => r.orphans.length);
const distinct = new Set(withOrphans.flatMap((r) => r.orphans));
console.log("Translation entries whose English text is not in the source (report only, candidates)");
console.log(`${distinct.size} distinct text(s) in ${withOrphans.length} of ${report.length} catalogue file(s).`);
const limit = process.argv.includes("--all") ? Infinity : 10;
for (const r of withOrphans) {
  console.log(`\n${r.file}: ${r.orphans.length} of ${r.total}`);
  for (const k of r.orphans.slice(0, limit)) console.log(`  ${JSON.stringify(k)}`);
  if (r.orphans.length > limit) console.log(`  ... ${r.orphans.length - limit} more (run with --all)`);
}
