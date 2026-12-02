// Usage: node scripts/check_catalogue.mjs <code> [--file path]
// Checks a Rust catalogue against rust_keys.json: valid JSON, known keys, same {} count as English, no empty values.
import fs from "node:fs";
const code = process.argv[2];
const file = process.argv[4] ?? `moth-core/src/i18n/catalogues/${code}.json`;
const keys = JSON.parse(fs.readFileSync("moth-core/src/i18n/rust_keys.json", "utf8"));
const known = new Map(keys.map((k) => [k.key, k.placeholders]));
const cat = JSON.parse(fs.readFileSync(file, "utf8"));
const count = (s) => (s.match(/\{\}/g) ?? []).length;
const numbered = (s) => (s.match(/\{\d\}/g) ?? []).length;
let bad = 0, unknown = 0;
for (const [k, v] of Object.entries(cat)) {
  const base = k.split("|")[0].length < k.length && /\|(zero|one|two|few|many|other)$/.test(k) ? k.replace(/\|(zero|one|two|few|many|other)$/, "") : k;
  if (!known.has(k) && !known.has(base) && !known.has(base + "|other")) { unknown++; continue; }
  const want = count(base) + numbered(base);
  if (typeof v !== "string" || !v.trim()) { console.log("EMPTY", k); bad++; continue; }
  if (count(v) + numbered(v) !== want) { console.log("SLOTS", want, JSON.stringify(k), "=>", JSON.stringify(v)); bad++; }
}
const have = keys.filter((k) => k.key in cat).length;
console.log(`${code}: ${Object.keys(cat).length} entries, ${have}/${keys.length} keys covered, ${bad} bad, ${unknown} unknown`);
process.exit(bad ? 1 : 0);
