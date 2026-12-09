#!/usr/bin/env node
// Applies a translation patch to the catalogues: { "<lang>": { "root" | "ui" | "views": { "<English key>": "<text>" } } }.
// All or nothing: if any entry is refused, no file is written and the exit code is 1. An entry is refused when the
// language or file does not exist, the text is empty, the key is not in the English lists, or the `{}` count breaks
// the check_catalogues.mjs slot rules. Existing keys keep their place, a new plural form goes after its siblings, any
// other new key goes at the end, and each file keeps its own indentation and final newline.
//
// Usage: node scripts/i18n_apply.mjs <patch.json> [--dry-run] [--root <repo>]
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { slotProblems } from "./check_catalogues.mjs";

const FILES = { root: "", ui: "ui/", views: "views/" };
const SUFFIX = /\|(zero|one|two|few|many|other)$/;
const baseOf = (k) => k.replace(SUFFIX, "");
const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

function format(data, original) {
  const indent = /^\{\r?\n([ \t]+)/.exec(original)?.[1] ?? "  ";
  return JSON.stringify(data, null, indent) + (original.endsWith("\n") ? "\n" : "");
}

function merge(entries, changes) {
  const list = Object.entries(entries);
  for (const [key, value] of Object.entries(changes)) {
    const at = list.findIndex(([k]) => k === key);
    if (at >= 0) { list[at] = [key, value]; continue; }
    const sibling = SUFFIX.test(key) ? list.findLastIndex(([k]) => SUFFIX.test(k) && baseOf(k) === baseOf(key)) : -1;
    list.splice(sibling >= 0 ? sibling + 1 : list.length, 0, [key, value]);
  }
  return Object.fromEntries(list);
}

/** Returns { errors, writes: [{ file, text }] }. Writes nothing itself. */
export function plan(repo, patch) {
  const i18n = path.join(repo, "moth-core/src/i18n");
  const read = (p) => JSON.parse(fs.readFileSync(p, "utf8"));
  const rustKeys = new Set(read(path.join(i18n, "rust_keys.json")).map((e) => e.key));
  const uiKeys = new Set(read(path.join(i18n, "ui_keys.json")));
  const english = new Set([...rustKeys, ...uiKeys]);
  const errors = [];
  const writes = [];
  if (!isObject(patch)) return { errors: ["the patch is not a JSON object"], writes };
  for (const [lang, files] of Object.entries(patch)) {
    if (!isObject(files)) { errors.push(`${lang}: not an object of files`); continue; }
    for (const [name, changes] of Object.entries(files)) {
      const where = `${lang}/${name}`;
      if (!(name in FILES) || !/^[a-z]{2,3}$/.test(lang)) { errors.push(`${where}: no such catalogue`); continue; }
      const file = path.join(i18n, "catalogues", `${FILES[name]}${lang}.json`);
      if (!fs.existsSync(file)) { errors.push(`${where}: no such catalogue`); continue; }
      if (!isObject(changes)) { errors.push(`${where}: not an object of entries`); continue; }
      const original = fs.readFileSync(file, "utf8");
      const entries = JSON.parse(original);
      if (format(entries, original) !== original) { errors.push(`${where}: the file's formatting cannot be kept, edit it by hand`); continue; }
      const known = name === "ui" ? uiKeys : english;
      for (const [key, value] of Object.entries(changes)) {
        const at = `${where}: ${JSON.stringify(key)}`;
        if (typeof value !== "string" || !value.trim()) { errors.push(`${at} is empty or not text`); continue; }
        const base = baseOf(key);
        if (!known.has(key) && !known.has(base) && !known.has(`${base}|other`)) { errors.push(`${at} is not an English key`); continue; }
        for (const p of slotProblems({ [key]: value }, english)) errors.push(`${where}: ${p}`);
      }
      const text = format(merge(entries, changes), original);
      if (text !== original) writes.push({ file, text });
    }
  }
  return { errors, writes };
}

export function apply(repo, patch, { dryRun = false } = {}) {
  const result = plan(repo, patch);
  if (!result.errors.length && !dryRun) for (const w of result.writes) fs.writeFileSync(w.file, w.text);
  return result;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const at = args.indexOf("--root");
  const repo = path.resolve(at >= 0 ? args[at + 1] : path.join(path.dirname(fileURLToPath(import.meta.url)), ".."));
  const file = args.find((a, i) => !a.startsWith("--") && (at < 0 || i !== at + 1));
  if (!file) { console.error("usage: node scripts/i18n_apply.mjs <patch.json> [--dry-run] [--root <repo>]"); process.exit(2); }
  const dryRun = args.includes("--dry-run");
  const { errors, writes } = apply(repo, JSON.parse(fs.readFileSync(file, "utf8")), { dryRun });
  if (errors.length) {
    console.error(`Refused, nothing written (${errors.length}):\n${errors.map((e) => `- ${e}`).join("\n")}`);
    process.exit(1);
  }
  console.log(`${dryRun ? "Would write" : "Wrote"} ${writes.length} catalogue file(s).`);
}
