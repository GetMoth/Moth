#!/usr/bin/env node
// Translation completeness: compares the English key lists (moth-core/src/i18n/rust_keys.json and ui_keys.json)
// with every catalogue in moth-core/src/i18n/catalogues/ and lists the missing keys per language.
//
// Usage: node scripts/check_catalogues.mjs [--strict] [--list] [--root <repo>]
//   default   report missing keys per language, fail (exit 1) only on structure problems
//   --strict  also fail when any language misses any key
//   --list    print every missing key, not just the counts and the first few
//
// Why missing keys do not fail CI by default: machine translations ship as they are, and the designer translates
// new English keys in batches (Nenad's decision, 2026-11-23). A missing key falls back to English at run time
// (`tr` in moth-core/src/i18n/mod.rs, `t`/`tp` in app/src/i18n/t.ts), so it is a gap, not a break. Failing on it
// would keep CI red between batches, so CI prints the per-language summary instead and `--strict` is there for the
// release check. What does fail is what would break a build or a lookup, or hide a missing key from this report:
//   - a catalogue that is not a flat JSON object of non-empty strings, or a language missing one of its three
//     files (catalogues/<code>.json, ui/<code>.json, views/<code>.json);
//   - a translation whose `{}`/`{1}` slot count differs from its English key (the text would drop or repeat a value),
//     except a zero, one or two plural form that leaves out its only slot, the count, because the word says it;
//   - a broken English source list: not an array, an entry without a key, a duplicate key, or a Rust `plural_of`
//     pointing at a key the list does not have.
//
// Where a key counts as present follows the lookups: a Rust key in the merged Rust + views + ui catalogue (the order
// `merged` in mod.rs reads them), a UI key in the ui catalogue only (the only file the frontend loads). A plural key
// `X|other` and its "one" form are present when the catalogue has `X` or any `X|<category>` entry; the UI's one/other
// pairs come from the `tp(n, one, other)` calls in app/src, found the way app/src/i18n/keys.test.ts finds them.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const CATEGORY = /\|(zero|one|two|few|many|other)$/;
const PLURAL_CALL = /\btp\([^,()]+(?:\([^()]*\))?[^,()]*,\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"/g;

export const slots = (s) => (s.match(/\{\d*\}/g) ?? []).length;
const baseOf = (k) => k.replace(CATEGORY, "");

/** Parses one catalogue file's text. Returns { entries } or { error }. */
export function parseCatalogue(text) {
  let data;
  try {
    data = JSON.parse(text);
  } catch (e) {
    return { error: `not valid JSON (${e.message})` };
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) return { error: "not a JSON object" };
  const bad = Object.entries(data).filter(([, v]) => typeof v !== "string" || !v.trim()).map(([k]) => k);
  if (bad.length) return { error: `${bad.length} empty or non-string value(s), first: ${JSON.stringify(bad[0])}` };
  return { entries: data };
}

/** Checks the English source lists. Returns a list of problems (empty when fine). */
export function checkSources(rustKeys, uiKeys) {
  const problems = [];
  if (!Array.isArray(rustKeys)) problems.push("rust_keys.json is not an array");
  if (!Array.isArray(uiKeys)) problems.push("ui_keys.json is not an array");
  if (problems.length) return problems;
  const seen = new Set();
  for (const e of rustKeys) {
    if (!e || typeof e.key !== "string" || !e.key) { problems.push(`rust_keys.json: entry without a key: ${JSON.stringify(e)}`); continue; }
    if (seen.has(e.key)) problems.push(`rust_keys.json: duplicate key ${JSON.stringify(e.key)}`);
    seen.add(e.key);
  }
  for (const e of rustKeys) {
    if (e?.plural_of && !seen.has(e.plural_of)) problems.push(`rust_keys.json: ${JSON.stringify(e.key)} is the one-form of ${JSON.stringify(e.plural_of)}, which is not in the list`);
  }
  const ui = new Set();
  for (const k of uiKeys) {
    if (typeof k !== "string" || !k) { problems.push(`ui_keys.json: not a key: ${JSON.stringify(k)}`); continue; }
    if (ui.has(k)) problems.push(`ui_keys.json: duplicate key ${JSON.stringify(k)}`);
    ui.add(k);
  }
  return problems;
}

/** Whether `cat` translates `key`, counting plural entries (`key|one`, `key|other`, ...) and the one-form's pair. */
function present(cat, plurals, key, pluralOf) {
  if (key in cat) return true;
  const base = baseOf(key);
  if (base !== key && base in cat) return true;
  const stems = [base];
  if (pluralOf) stems.push(baseOf(pluralOf));
  return stems.some((s) => plurals.has(s));
}

const pluralStems = (cat) => new Set(Object.keys(cat).filter((k) => CATEGORY.test(k)).map(baseOf));

/** A zero, one or two form may leave out the count when the word says it (Arabic يومين, "two days"): only for a key whose one slot is the count. */
const dropsOnlyTheCount = (k, v, base) => /\|(zero|one|two)$/.test(k) && slots(base) === 1 && slots(v) === 0;

/** Translations whose slot count differs from the English key's. Only keys the lists know are compared. */
function slotProblems(cat, english) {
  const out = [];
  for (const [k, v] of Object.entries(cat)) {
    const base = baseOf(k);
    if (!english.has(k) && !english.has(base) && !english.has(`${base}|other`)) continue;
    if (slots(v) !== slots(base) && !dropsOnlyTheCount(k, v, base)) out.push(`${JSON.stringify(k)} has ${slots(v)} slot(s), English has ${slots(base)}`);
  }
  return out;
}

/** Missing Rust and UI keys for one language. `uiPairs` maps a UI one-form to its other-form. */
export function missingFor({ root, views, ui }, rustKeys, uiKeys, uiPairs) {
  const merged = { ...root, ...views, ...ui };
  const mergedPlurals = pluralStems(merged);
  const uiPlurals = pluralStems(ui);
  return {
    rust: rustKeys.filter((e) => !present(merged, mergedPlurals, e.key, e.plural_of)).map((e) => e.key),
    ui: uiKeys.filter((k) => !present(ui, uiPlurals, k, uiPairs.get(k))).map((k) => k),
  };
}

/** one-form -> other-form for every `tp(n, "one", "other")` call in the app's sources (tests, gallery, mock left out). */
export function uiPluralPairs(appSrc) {
  const pairs = new Map();
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name);
      const rel = path.relative(appSrc, p);
      if (e.isDirectory()) { if (!/^(gallery|mock)$/.test(rel)) walk(p); continue; }
      if (!/\.tsx?$/.test(e.name) || /\.test\.tsx?$/.test(e.name)) continue;
      for (const m of fs.readFileSync(p, "utf8").matchAll(PLURAL_CALL)) {
        pairs.set(JSON.parse(`"${m[1]}"`), JSON.parse(`"${m[2]}"`));
      }
    }
  };
  if (fs.existsSync(appSrc)) walk(appSrc);
  return pairs;
}

export function run(repo, { strict = false, list = false, log = console.log } = {}) {
  const i18n = path.join(repo, "moth-core/src/i18n");
  const dir = path.join(i18n, "catalogues");
  const errors = [];
  const readJson = (file) => {
    try { return JSON.parse(fs.readFileSync(file, "utf8")); } catch (e) { errors.push(`${path.relative(repo, file)}: ${e.message}`); return null; }
  };
  const rustKeys = readJson(path.join(i18n, "rust_keys.json"));
  const uiKeys = readJson(path.join(i18n, "ui_keys.json"));
  if (errors.length) return finish(errors, [], { strict, log });
  errors.push(...checkSources(rustKeys, uiKeys));
  if (errors.length) return finish(errors, [], { strict, log });

  const codes = (sub) => new Set(fs.readdirSync(path.join(dir, sub)).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5)));
  const sets = { "": codes(""), "ui/": codes("ui"), "views/": codes("views") };
  const all = [...new Set(Object.values(sets).flatMap((s) => [...s]))].sort();
  const english = new Set([...rustKeys.map((e) => e.key), ...uiKeys]);
  const uiPairs = uiPluralPairs(path.join(repo, "app/src"));
  const rows = [];
  for (const code of all) {
    const files = {};
    for (const [sub, set] of Object.entries(sets)) {
      const rel = `moth-core/src/i18n/catalogues/${sub}${code}.json`;
      if (!set.has(code)) { errors.push(`${rel}: missing (every language needs its Rust, ui and views catalogue)`); continue; }
      const parsed = parseCatalogue(fs.readFileSync(path.join(repo, rel), "utf8"));
      if (parsed.error) { errors.push(`${rel}: ${parsed.error}`); continue; }
      for (const p of slotProblems(parsed.entries, english)) errors.push(`${rel}: ${p}`);
      files[sub === "" ? "root" : sub.slice(0, -1)] = parsed.entries;
    }
    if (!files.root || !files.ui || !files.views) continue;
    rows.push({ code, ...missingFor(files, rustKeys, uiKeys, uiPairs) });
  }
  return finish(errors, rows, { strict, list, log, totals: { rust: rustKeys.length, ui: uiKeys.length } });
}

function finish(errors, rows, { strict, list = false, log, totals = { rust: 0, ui: 0 } }) {
  const lines = [];
  if (rows.length) {
    lines.push(`Translation catalogues: ${rows.length} languages, ${totals.rust} Rust keys, ${totals.ui} UI keys (English is the source).`);
    lines.push("", "| Language | Missing Rust keys | Missing UI keys |", "|---|---|---|");
    for (const r of rows) lines.push(`| ${r.code} | ${r.rust.length} | ${r.ui.length} |`);
    // Keys every language misses are the usual case (a new batch for the designer): print them once.
    const common = (side) => rows.reduce((acc, r) => acc.filter((k) => r[side].includes(k)), rows[0][side]);
    for (const side of ["rust", "ui"]) {
      const shared = common(side);
      if (!shared.length) continue;
      const shown = list ? shared : shared.slice(0, 10);
      lines.push("", `Missing in every language (${side === "rust" ? "Rust" : "UI"}, ${shared.length}):`);
      for (const k of shown) lines.push(`- ${JSON.stringify(k)}`);
      if (shown.length < shared.length) lines.push(`- ... ${shared.length - shown.length} more (--list prints all)`);
      for (const r of rows) {
        const own = r[side].filter((k) => !shared.includes(k));
        if (own.length) lines.push(`  ${r.code} also misses ${own.length}: ${(list ? own : own.slice(0, 5)).map((k) => JSON.stringify(k)).join(", ")}${!list && own.length > 5 ? ", ..." : ""}`);
      }
    }
  }
  const gaps = rows.some((r) => r.rust.length || r.ui.length);
  if (errors.length) {
    lines.push("", `Structure problems (${errors.length}), these fail the check:`);
    for (const e of errors) lines.push(`- ${e}`);
  }
  const failed = errors.length > 0 || (strict && gaps);
  lines.push("", failed
    ? (errors.length ? "FAIL: fix the structure problems above." : "FAIL (--strict): some languages miss keys.")
    : gaps ? "OK: missing keys fall back to English and are reported only (run with --strict to fail on them)." : "OK: every language has every key.");
  const text = lines.join("\n");
  log(text);
  return { failed, errors, rows, text };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const at = args.indexOf("--root");
  const repo = at >= 0 ? path.resolve(args[at + 1]) : path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const { failed, text } = run(repo, { strict: args.includes("--strict"), list: args.includes("--list") });
  // On GitHub Actions the same report goes to the job's summary page.
  if (process.env.GITHUB_STEP_SUMMARY) {
    try { fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${text}\n`); } catch { /* the summary is a convenience */ }
  }
  process.exit(failed ? 1 : 0);
}
