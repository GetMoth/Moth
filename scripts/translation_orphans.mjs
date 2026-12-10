#!/usr/bin/env node
// Report-only: lists translation entries whose English text no longer appears in the source.
// English text is the key, so a copy edit leaves the old text behind in every catalogue. Always exits 0.
// The key lists (rust_keys.json, ui_keys.json) hold only the texts the extractors found, so an entry also
// counts as live when its text is a string in a .rs/.ts/.tsx/.kt file, or when every fixed piece around its
// {} slots is one, cut where a string or a template slot starts or ends ("Update " + name, `${n} updated.`).
// A piece that is only part of a longer sentence ("Update Moth") does not count.
// Tests, `#[cfg(test)]` modules, whole-line comments and line-leading block comments are left out, so a text
// quoted only there counts as dead.
// A text built from pieces at run time can show up here although it is in use: treat the list as candidates.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, dirname, extname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const read = (p) => JSON.parse(readFileSync(p, "utf8"));
const SKIP = new Set(["node_modules", "target", "catalogues", "fixtures", "bindings", "gen", "dist", "build"]);
const SOURCE = new Set([".rs", ".ts", ".tsx", ".kt"]);
const TEST_FILE = /(\.test\.tsx?|(^|_)tests?\.rs)$/;
const TEST_DIR = new Set(["tests", "__tests__"]);
// A `#[cfg(test)]` module (at any depth, `cfg(all(test, ..))` too) runs to its matching `}`, counted past
// strings, raw strings and char literals. Whole-line `//` comments and block comments that start a line
// (JSX `{/* */}` too) go as well.
const TEST_MOD = /^[ \t]*#\[cfg\((?:all\()?test\b[^\n]*\]\s*\n(?:[ \t]*#\[[^\n]*\]\s*\n)*[ \t]*(?:pub(?:\([a-z]+\))? )?mod [A-Za-z_][A-Za-z0-9_]*\s*\{/gm;
function closeOf(src, open) {
  let depth = 0;
  for (let i = open; i < src.length; i++) {
    const c = src[i];
    const raw = /^r(#*)"/.exec(src.slice(i, i + 10));
    const char = c === "'" && /^'(?:\\[^']{1,8}|[^\\'])'/.exec(src.slice(i, i + 12));
    if (raw && !/[A-Za-z0-9_]/.test((src[i - 1] === "b" ? src[i - 2] : src[i - 1]) ?? "")) {
      const end = src.indexOf('"' + raw[1], i + raw[0].length);
      if (end < 0) return src.length;
      i = end + raw[1].length;
    } else if (c === '"') {
      for (i++; i < src.length && src[i] !== '"'; i++) if (src[i] === "\\") i++;
    } else if (char) {
      i += char[0].length - 1;
    } else if (c === "/" && src[i + 1] === "/") {
      i = src.indexOf("\n", i);
      if (i < 0) return src.length;
    } else if (c === "{") depth++;
    else if (c === "}" && --depth === 0) return i + 1;
  }
  return src.length;
}
function withoutTests(src) {
  let out = "";
  let at = 0;
  for (const m of src.matchAll(TEST_MOD)) {
    if (m.index < at) continue;
    out += src.slice(at, m.index);
    at = closeOf(src, m.index + m[0].length - 1);
  }
  return (out + src.slice(at))
    .replace(/^[ \t]*\{?\/\*[\s\S]*?\*\/\}?/gm, "")
    .replace(/^[ \t]*\/\/.*$/gm, "");
}
function walk(dir, parts) {
  for (const name of readdirSync(dir)) {
    if (SKIP.has(name) || TEST_DIR.has(name)) continue;
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p, parts);
    else if (SOURCE.has(extname(name)) && !TEST_FILE.test(name)) parts.push(withoutTests(readFileSync(p, "utf8")));
  }
}

const baseOf = (key) => key.replace(/\|[a-z]+$/, "");
const QUOTE = "\"'`";
const escape = (t) => t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Orphan candidates per catalogue file of `repo`: [{ file, total, orphans }]. */
export function orphanReport(repo, dirs = ["catalogues", "catalogues/ui"]) {
  const i18n = join(repo, "moth-core/src/i18n");
  const listed = new Set([...read(join(i18n, "rust_keys.json")).map((k) => k.key), ...read(join(i18n, "ui_keys.json"))]);
  const parts = [];
  for (const d of ["moth-core/src", "src-tauri/src", "app/src", "src-tauri/gen/android/app/src/main"]) {
    const p = join(repo, d);
    if (existsSync(p)) walk(p, parts);
  }
  const corpus = parts
    .join("\n")
    .replace(/\\u\{([0-9a-fA-F]{1,6})\}/g, (_, h) => String.fromCodePoint(parseInt(h, 16)))
    .replace(/\\u([0-9a-fA-F]{4})/g, (_, h) => String.fromCharCode(parseInt(h, 16)))
    .replace(/\\(["'])/g, "$1")
    .replace(/\\n/g, "\n")
    .replace(/\\\n\s*/g, "");
  const cache = new Map();
  function live(key) {
    const k = baseOf(key);
    if (!cache.has(k)) cache.set(k, check(k));
    return cache.get(k);
  }
  // A piece next to a slot must end (or start) where a string or a template slot does; the key's own
  // first and last piece must start (or end) at a quote.
  function pieceIn(piece, first, last) {
    const before = first ? `[${QUOTE}]` : `[${QUOTE}}]`;
    const after = last ? `[${QUOTE}]` : `(?:[${QUOTE}{]|\\$\\{)`;
    return new RegExp(`${before}${escape(piece)}${after}`).test(corpus);
  }
  function check(k) {
    if (listed.has(k) || corpus.includes(k)) return true;
    const pieces = k.split(/\{\d*\}/);
    if (pieces.length < 2) return false;
    const fixed = pieces.map((p, i) => ({ p, first: i === 0, last: i === pieces.length - 1 })).filter(({ p }) => p.trim().length >= 3);
    return fixed.length > 0 && fixed.every(({ p, first, last }) => pieceIn(p, first, last));
  }

  const report = [];
  for (const dir of dirs) {
    const folder = join(i18n, dir);
    for (const file of readdirSync(folder).filter((f) => f.endsWith(".json")).sort()) {
      const keys = Object.keys(read(join(folder, file)));
      report.push({ file: `${dir}/${file}`, total: keys.length, orphans: keys.filter((k) => !live(k)) });
    }
  }
  return report;
}

function main() {
  const report = orphanReport(join(dirname(fileURLToPath(import.meta.url)), ".."));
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
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
