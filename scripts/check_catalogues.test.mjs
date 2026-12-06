// Tests for the translation completeness check, on throwaway catalogue trees.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { checkSources, missingFor, parseCatalogue, run } from "./check_catalogues.mjs";

function tree({ rust = [], ui = [], cats = {}, app = "" }) {
  const repo = mkdtempSync(path.join(os.tmpdir(), "moth-cat-"));
  const i18n = path.join(repo, "moth-core/src/i18n");
  for (const sub of ["", "ui", "views"]) mkdirSync(path.join(i18n, "catalogues", sub), { recursive: true });
  writeFileSync(path.join(i18n, "rust_keys.json"), JSON.stringify(rust));
  writeFileSync(path.join(i18n, "ui_keys.json"), JSON.stringify(ui));
  for (const [file, body] of Object.entries(cats)) writeFileSync(path.join(i18n, "catalogues", file), typeof body === "string" ? body : JSON.stringify(body));
  mkdirSync(path.join(repo, "app/src"), { recursive: true });
  writeFileSync(path.join(repo, "app/src/A.tsx"), app);
  return repo;
}

const quiet = () => {};

test("a catalogue must be a flat object of non-empty strings", () => {
  assert.ok(parseCatalogue("{").error);
  assert.ok(parseCatalogue("[]").error);
  assert.ok(parseCatalogue('{"a": ""}').error);
  assert.ok(parseCatalogue('{"a": 1}').error);
  assert.deepEqual(parseCatalogue('{"a": "b"}').entries, { a: "b" });
});

test("the English lists must be well formed, and plural_of must point inside the list", () => {
  assert.deepEqual(checkSources([{ key: "a" }], ["b"]), []);
  assert.equal(checkSources([{ key: "a" }, { key: "a" }], []).length, 1);
  assert.equal(checkSources([{ key: "{} game", plural_of: "{} games|other" }], []).length, 1);
  assert.equal(checkSources({}, []).length, 1);
});

test("plural keys count as present through any category entry, the one-form through its pair", () => {
  const rust = [{ key: "{} game", plural_of: "{} games|other" }, { key: "{} games|other" }, { key: "Hello" }];
  const ui = ["{} row", "{} rows", "Bye"];
  const pairs = new Map([["{} row", "{} rows"]]);
  const got = missingFor({ root: { "{} games|few": "x {}" }, views: {}, ui: { "{} rows|one": "{} r" } }, rust, ui, pairs);
  assert.deepEqual(got, { rust: ["Hello"], ui: ["Bye"] });
  // A Rust key may come from the ui or views catalogue (moth-core merges all three); a UI key only from ui.
  const merged = missingFor({ root: {}, views: { Hello: "Hallo" }, ui: {} }, [{ key: "Hello" }], ["Hello"], new Map());
  assert.deepEqual(merged, { rust: [], ui: ["Hello"] });
});

test("missing keys are reported, and fail only with --strict", () => {
  const repo = tree({
    rust: [{ key: "Hi {}" }, { key: "New" }],
    ui: ["{} row", "{} rows"],
    cats: { "de.json": { "Hi {}": "Hallo {}" }, "ui/de.json": { "{} rows|other": "{} Zeilen" }, "views/de.json": {} },
    app: 'tp(n, "{} row", "{} rows")',
  });
  const soft = run(repo, { log: quiet });
  assert.equal(soft.failed, false);
  assert.deepEqual(soft.rows, [{ code: "de", rust: ["New"], ui: [] }]);
  assert.equal(run(repo, { strict: true, log: quiet }).failed, true);
});

test("a malformed file, a missing file or a slot mismatch fails without --strict", () => {
  const base = { rust: [{ key: "Hi {}" }], ui: [] };
  const bad = (cats) => run(tree({ ...base, cats }), { log: quiet });
  assert.equal(bad({ "de.json": "{", "ui/de.json": {}, "views/de.json": {} }).failed, true);
  assert.equal(bad({ "de.json": {}, "ui/de.json": {} }).failed, true);
  assert.equal(bad({ "de.json": { "Hi {}": "Hallo" }, "ui/de.json": {}, "views/de.json": {} }).failed, true);
  assert.equal(bad({ "de.json": { "Hi {}": "Hallo {}" }, "ui/de.json": {}, "views/de.json": {} }).failed, false);
});

test("a dual form may leave out the count slot but no other form may", () => {
  const base = { rust: [{ key: "every {} months" }], ui: [] };
  const run1 = (entries) => run(tree({ ...base, cats: { "ar.json": entries, "ui/ar.json": {}, "views/ar.json": {} } }), { log: quiet });
  assert.equal(run1({ "every {} months": "كل {} شهر", "every {} months|two": "كل شهرين" }).failed, false);
  assert.equal(run1({ "every {} months": "كل {} شهر", "every {} months|few": "كل أشهر" }).failed, true);
  assert.equal(run1({ "every {} months": "كل {} شهر", "every {} months|two": "كل {} {} شهرين" }).failed, true);
});
