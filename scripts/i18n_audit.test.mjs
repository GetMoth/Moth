// Tests for the translation audit and the patch applier, on throwaway catalogue trees.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { apply } from "./i18n_apply.mjs";
import { audit, countTable, englishLeak, missingForms, rustCategory } from "./i18n_audit.mjs";

function tree({ rust = [], ui = [], cats = {}, app = "", glossary }) {
  const repo = mkdtempSync(path.join(os.tmpdir(), "moth-i18n-"));
  const i18n = path.join(repo, "moth-core/src/i18n");
  for (const sub of ["", "ui", "views"]) mkdirSync(path.join(i18n, "catalogues", sub), { recursive: true });
  writeFileSync(path.join(i18n, "rust_keys.json"), JSON.stringify(rust));
  writeFileSync(path.join(i18n, "ui_keys.json"), JSON.stringify(ui));
  if (glossary) writeFileSync(path.join(i18n, "glossary.json"), JSON.stringify(glossary));
  for (const [file, body] of Object.entries(cats)) writeFileSync(path.join(i18n, "catalogues", file), typeof body === "string" ? body : JSON.stringify(body));
  mkdirSync(path.join(repo, "app/src"), { recursive: true });
  writeFileSync(path.join(repo, "app/src/A.tsx"), app);
  return repo;
}

const lang = (code, root = {}, ui = {}, views = {}) => ({ [`${code}.json`]: root, [`ui/${code}.json`]: ui, [`views/${code}.json`]: views });
const of = (result, category) => result.defects.filter((d) => d.category === category);

test("plural categories follow plural.rs", () => {
  const got = (code, ns) => ns.map((n) => rustCategory(code, n));
  assert.deepEqual(got("sr", [1, 2, 5, 11, 21]), ["one", "few", "many", "many", "one"]);
  assert.deepEqual(got("ar", [0, 1, 2, 3, 11, 100]), ["zero", "one", "two", "few", "many", "other"]);
  assert.deepEqual(got("lv", [0, 1, 2, 11]), ["zero", "one", "other", "zero"]);
  assert.deepEqual(got("fr", [0, 1, 2]), ["one", "one", "other"]);
});

test("a plain entry covers 'other', and 'one' only where one means 1", () => {
  const german = { categories: ["other", "one"], oneIsOne: true };
  const french = { categories: ["other", "one"], oneIsOne: false };
  const cat = { "{} games": "x", "{} game": "y" };
  assert.deepEqual(missingForms(cat, "{} game", "{} games", german), []);
  assert.deepEqual(missingForms(cat, "{} game", "{} games", french), ["one"]);
});

test("Rust texts follow moth-core's categories and UI texts follow Intl's", () => {
  const result = audit(tree({
    rust: [{ key: "{} game", plural_of: "{} games|other" }, { key: "{} games|other" }],
    ui: ["{} row", "{} rows"],
    app: 'tp(n, "{} row", "{} rows")',
    cats: lang("sr", {}, { "{} rows|one": "{} a", "{} rows|few": "{} b" }, { "{} games|one": "{} c", "{} games|few": "{} d", "{} games|other": "{} e" }),
  }));
  assert.deepEqual(of(result, "plural").map((d) => [d.file, d.key]), [["views", "{} games|many"], ["ui", "{} rows|other"]]);
});

test("slot, edge, theme, glossary and orphan defects are found", () => {
  const result = audit(tree({
    rust: [{ key: "Hi {}" }, { key: " at a time." }, { key: "Open the Queue" }],
    ui: ["Night", "Night reminder"],
    app: 't("Night"); t("Night reminder"); const a = ["Hi {}", " at a time.", "Open the Queue"];',
    glossary: { de: { Queue: "Warteschlange" } },
    cats: lang("de", { "Hi {}": "Hallo", " at a time.": "am Stück.", "Open the Queue": "Liste öffnen", "Gone for good": "Weg" }, { Night: "Nacht", "Night reminder": "Nachterinnerung" }),
  }));
  for (const [category, key] of [["slot", "Hi {}"], ["edge", " at a time."], ["theme", "Night"], ["glossary", "Open the Queue"], ["orphan", "Gone for good"]]) {
    assert.deepEqual(of(result, category).map((d) => d.key), [key], category);
  }
  assert.match(countTable(result.langs, result.defects), /\| total \| 1 \| 0 \| 1 \| 1 \| 0 \| 1 \| 1 \| 5 \|/);
});

test("a leak is four or more English words left as they are, brands and addresses aside", () => {
  assert.equal(englishLeak("Save the game now", "Save the game now"), true);
  assert.equal(englishLeak("Save the game now", "Spiel jetzt speichern"), false);
  assert.equal(englishLeak("Steam Deck and GOG Galaxy", "Steam Deck and GOG Galaxy"), false);
  assert.equal(englishLeak("Open https://getmoth.app/discord now", "Open https://getmoth.app/discord now"), false);
});

test("a patch keeps order and formatting, and places a new plural form after its siblings", () => {
  const repo = tree({
    rust: [{ key: "A" }, { key: "{} games|other" }, { key: "Z" }],
    cats: { ...lang("sr"), "sr.json": '{\n  "A": "a",\n  "{} games|one": "{} b",\n  "Z": "z"\n}', "ui/sr.json": "{}\n" },
  });
  const { errors, writes } = apply(repo, { sr: { root: { "{} games|few": "{} c", A: "aa" } } });
  assert.deepEqual(errors, []);
  assert.equal(writes.length, 1);
  assert.equal(readFileSync(writes[0].file, "utf8"), '{\n  "A": "aa",\n  "{} games|one": "{} b",\n  "{} games|few": "{} c",\n  "Z": "z"\n}');
});

test("one bad entry refuses the whole patch", () => {
  const repo = tree({ rust: [{ key: "Hi {}" }, { key: "A" }], ui: [], cats: lang("de", { A: "a" }) });
  const file = path.join(repo, "moth-core/src/i18n/catalogues/de.json");
  const before = readFileSync(file, "utf8");
  for (const bad of [{ "Hi {}": "Hallo" }, { Nope: "x" }, { A: " " }]) {
    assert.equal(apply(repo, { de: { root: { A: "b", ...bad } } }).errors.length, 1);
  }
  assert.equal(apply(repo, { de: { ui: { A: "b" } } }).errors.length, 1);
  assert.equal(apply(repo, { xx: { root: { A: "b" } } }).errors.length, 1);
  assert.equal(readFileSync(file, "utf8"), before);
});
