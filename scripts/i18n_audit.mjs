#!/usr/bin/env node
// Translation defect audit: reads the English key lists and every catalogue of every language and reports what is
// wrong, so fixes can be made from a small delta instead of whole catalogue files. Report only, exits 0.
//
// Usage: node scripts/i18n_audit.mjs [--json] [--lang de,sr] [--category plural,edge] [--root <repo>]
//   default    a defect count table, language by category
//   --json     the defects themselves, as compact JSON
//
// Categories:
//   slot      the translation's `{}` count differs from its English key (check_catalogues.mjs rules)
//   plural    a plural form the lookup selects for this language has no entry. Rust texts follow
//             moth-core/src/i18n/plural.rs over the merged catalogue, UI texts follow Intl.PluralRules over ui/
//   edge      leading or trailing whitespace of the English key added or dropped
//   theme     a theme name translated
//   leak      an English text of four or more words left as it is
//   glossary  a term of moth-core/src/i18n/glossary.json (optional: { "de": { "Queue": "Warteschlange" | ["..."] } })
//             not used in the translation of a text that has it
//   orphan    an entry whose English text is no longer in the source (translation_orphans.mjs, candidates)
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { slotProblems, uiPluralPairs } from "./check_catalogues.mjs";
import { orphanReport } from "./translation_orphans.mjs";

export const CATEGORIES = ["slot", "plural", "edge", "theme", "leak", "glossary", "orphan"];
export const FILES = { root: "", ui: "ui/", views: "views/" };
export const THEMES = ["Night", "Void", "Arctic", "Sweetheart", "Christmas", "Coffee", "Paper", "Cassette", "Polar", "CRT", "Reef"];
const SUFFIX = /\|(zero|one|two|few|many|other)$/;
const baseOf = (k) => k.replace(SUFFIX, "");

/** The category moth-core picks for a count: a port of plural_category in moth-core/src/i18n/plural.rs. */
export function rustCategory(lang, count) {
  const n = Math.abs(count);
  const m10 = n % 10;
  const m100 = n % 100;
  const few = m10 >= 2 && m10 <= 4 && !(m100 >= 12 && m100 <= 14);
  switch (lang) {
    case "ja": case "ko": case "zh": case "id": case "vi": return "other";
    case "ar": return n === 0 ? "zero" : n === 1 ? "one" : n === 2 ? "two" : m100 >= 3 && m100 <= 10 ? "few" : m100 >= 11 ? "many" : "other";
    case "he": return n === 1 ? "one" : n === 2 ? "two" : "other";
    case "fr": case "pt": return n === 0 || n === 1 ? "one" : "other";
    case "ru": case "uk": case "sr": return m10 === 1 && m100 !== 11 ? "one" : few ? "few" : "many";
    case "pl": return n === 1 ? "one" : few ? "few" : "many";
    case "lv": return m10 === 0 || (m100 >= 11 && m100 <= 19) ? "zero" : m10 === 1 ? "one" : "other";
    case "cs": return n === 1 ? "one" : n >= 2 && n <= 4 ? "few" : "other";
    default: return n === 1 ? "one" : "other";
  }
}

const uiCategory = (lang) => {
  const rules = new Intl.PluralRules(lang);
  return (n) => rules.select(n);
};

/** The categories `select` gives for whole numbers, plus "other" (the fallback), and whether "one" means only 1. */
function categoriesOf(select) {
  const seen = new Set(["other"]);
  let ones = 0;
  for (let n = 0; n < 200; n++) {
    const c = select(n);
    seen.add(c);
    if (c === "one") ones++;
  }
  return { categories: [...seen], oneIsOne: ones === 1 && select(1) === "one" };
}

/** The forms of the plural text `one`/`other` that `cat` lacks. A plain entry covers "other", and "one" where only 1 is "one". */
export function missingForms(cat, one, other, { categories, oneIsOne }) {
  return categories.filter((c) => {
    if (`${other}|${c}` in cat) return false;
    if (c === "other" && other in cat) return false;
    if (c === "one" && oneIsOne && one !== undefined && one in cat) return false;
    return true;
  });
}

const edges = (s) => [/^\s/.test(s), /\s$/.test(s)];
export function edgeMismatch(key, value) {
  const [a, b] = edges(baseOf(key));
  const [c, d] = edges(value);
  return a !== c || b !== d;
}

export function themeTranslated(key, value) {
  const english = baseOf(key);
  return THEMES.filter((name) => {
    const named = english === name || new RegExp(`\\b${name} theme\\b|\\btheme ${name}\\b`).test(english);
    return named && !value.includes(name);
  });
}

const BRANDS = /\b(?:Moth|Steam Deck|Steam|GOG Galaxy|GOG|Epic Games|Epic|Xbox|PlayStation|Nintendo Switch|Nintendo|HowLongToBeat|Android|Windows|Linux|Proton|Ko-fi|Polar|GitHub)\b/g;
export function englishLeak(key, value) {
  const english = baseOf(key);
  if (value !== english) return false;
  const words = english
    .replace(/\{\d*\}/g, " ")
    .replace(/\b(?:https?:\/\/|www\.)\S+|\S+\.(?:app|com|org|net|io)\S*/g, " ")
    .replace(BRANDS, " ")
    .split(/\s+/)
    .filter((w) => /\p{L}{2,}|^[AaI]$/u.test(w) && !/[_/\\=<>]|\p{L}\.\p{L}/u.test(w));
  return words.length >= 4;
}

const escape = (t) => t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
export function glossaryMisses(terms, key, value) {
  const english = baseOf(key);
  const text = value.toLowerCase();
  return Object.entries(terms ?? {})
    .filter(([term, wanted]) => new RegExp(`(?<![\\p{L}])${escape(term)}(?![\\p{L}])`, "iu").test(english) && ![wanted].flat().some((w) => text.includes(w.toLowerCase())))
    .map(([term]) => term);
}

export function audit(repo) {
  const i18n = path.join(repo, "moth-core/src/i18n");
  const read = (p) => JSON.parse(fs.readFileSync(p, "utf8"));
  const rustKeys = read(path.join(i18n, "rust_keys.json"));
  const uiKeys = read(path.join(i18n, "ui_keys.json"));
  const glossaryFile = path.join(i18n, "glossary.json");
  const glossary = fs.existsSync(glossaryFile) ? read(glossaryFile) : null;
  const english = new Set([...rustKeys.map((e) => e.key), ...uiKeys]);

  // other-form -> one-form; the key list names no one-form when both texts are the same
  const rustPlurals = new Map();
  for (const e of rustKeys) if (e.key.endsWith("|other")) rustPlurals.set(baseOf(e.key), baseOf(e.key));
  for (const e of rustKeys) if (e.plural_of) rustPlurals.set(baseOf(e.plural_of), e.key);
  const uiPlurals = new Map([...uiPluralPairs(path.join(repo, "app/src"))].map(([one, other]) => [other, one]));

  const dir = path.join(i18n, "catalogues");
  const langs = fs.readdirSync(dir).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5)).sort();
  const defects = [];
  for (const lang of langs) {
    const files = {};
    for (const [file, sub] of Object.entries(FILES)) {
      files[file] = read(path.join(dir, `${sub}${lang}.json`));
      for (const [key, value] of Object.entries(files[file])) {
        const add = (category, detail) => defects.push({ category, lang, file, key, value, ...(detail && { detail }) });
        for (const p of slotProblems({ [key]: value }, english)) add("slot", p.slice(JSON.stringify(key).length + 1));
        if (edgeMismatch(key, value)) add("edge");
        const themes = themeTranslated(key, value);
        if (themes.length) add("theme", themes.join(", "));
        if (englishLeak(key, value)) add("leak");
        const terms = glossaryMisses(glossary?.[lang], key, value);
        if (terms.length) add("glossary", terms.join(", "));
      }
    }
    const merged = { ...files.root, ...files.views, ...files.ui };
    const sides = [
      ["rust", rustPlurals, merged, categoriesOf((n) => rustCategory(lang, n))],
      ["ui", uiPlurals, files.ui, categoriesOf(uiCategory(lang))],
    ];
    for (const [side, families, cat, wanted] of sides) {
      for (const [other, one] of families) {
        const forms = missingForms(cat, one, other, wanted);
        if (!forms.length) continue;
        // Where the family's other entries are, so a patch can name the file.
        const holds = (c) => Object.keys(c).some((k) => baseOf(k) === other || k === one);
        const file = side === "ui" ? "ui" : (["ui", "views", "root"].find((f) => holds(files[f])) ?? "root");
        for (const form of forms) defects.push({ category: "plural", lang, file, key: `${other}|${form}`, detail: side });
      }
    }
  }
  for (const r of orphanReport(repo, ["catalogues", "catalogues/ui", "catalogues/views"])) {
    const name = path.basename(r.file, ".json");
    const parent = path.basename(path.dirname(r.file));
    for (const key of r.orphans) defects.push({ category: "orphan", lang: name, file: parent === "catalogues" ? "root" : parent, key });
  }
  return { langs, defects, glossary: glossary !== null };
}

export function countTable(langs, defects, categories = CATEGORIES) {
  const rows = langs.map((lang) => [lang, ...categories.map((c) => defects.filter((d) => d.lang === lang && d.category === c).length)]);
  const totals = ["total", ...categories.map((_, i) => rows.reduce((sum, r) => sum + r[i + 1], 0))];
  const head = ["lang", ...categories, "all"];
  const body = [...rows, totals].map((r) => [...r, r.slice(1).reduce((a, b) => a + b, 0)]);
  return [`| ${head.join(" | ")} |`, `|${head.map(() => "---").join("|")}|`, ...body.map((r) => `| ${r.join(" | ")} |`)].join("\n");
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
  const repo = path.resolve(option("--root") ?? path.join(path.dirname(fileURLToPath(import.meta.url)), ".."));
  const result = audit(repo);
  const only = option("--lang")?.split(",");
  const categories = option("--category")?.split(",") ?? CATEGORIES;
  const langs = only ?? result.langs;
  const defects = result.defects.filter((d) => langs.includes(d.lang) && categories.includes(d.category));
  if (args.includes("--json")) console.log(JSON.stringify(defects));
  else console.log(`${countTable(langs, defects, categories)}\n${result.glossary ? "" : "\nNo glossary.json yet, so glossary consistency was not checked."}`);
}
