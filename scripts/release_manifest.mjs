#!/usr/bin/env node
// Writes the update manifest a release attaches (`update-manifest.json`), in the shape
// moth_core::update::parse_manifest reads, and checks a tag against the version in the tree.
// Used by .github/workflows/release.yml; see src-tauri/README.md "Updates".
//
//   node scripts/release_manifest.mjs check-tag <tag>
//       Prints the version of a `v<version>` tag when it equals the version in src-tauri/tauri.conf.json,
//       src-tauri/Cargo.toml and app/package.json, release-notes/<version>.json passes the app's checks
//       and moth-core/src/update.rs embeds it. Exits 1 with the reason otherwise.
//   node scripts/release_manifest.mjs write --version <v> --base-url <https url> --out <file>
//       --asset <kind>=<file> [--asset ...]
//       Writes the manifest: version, the release notes from release-notes/<v>.json, and one asset per
//       --asset (kind windows_exe, app_image, deb, rpm or apk; url = base url + file name; sha256 and size
//       read from the file). The connector pauses and sync floor are left out: those are set on the
//       live list at updates.getmoth.app, and the app keeps the stricter of the two.
//   node scripts/release_manifest.mjs body --manifest <update-manifest.json> --out <file>
//       Writes the GitHub release text: the notes' summary and changes, then each file's size and sha256.
import { createHash } from "node:crypto";
import { readFileSync, realpathSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

// The limits of moth_core::update (MAX_MANIFEST_BYTES, MAX_INSTALLER_BYTES, InstallKind, validate_notes).
export const MAX_MANIFEST_BYTES = 64 * 1024;
export const MAX_INSTALLER_BYTES = 400 * 1024 * 1024;
export const KINDS = ["windows_exe", "app_image", "deb", "rpm", "apk"];

class Refusal extends Error {}

function fail(message) {
  throw new Refusal(message);
}

const VERSION = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/;

export function isVersion(v) {
  return typeof v === "string" && VERSION.test(v) && !v.includes("..");
}

function isDate(d) {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(d ?? "");
  return !!m && +m[2] >= 1 && +m[2] <= 12 && +m[3] >= 1 && +m[3] <= 31;
}

const oneLine = (s, max) => typeof s === "string" && s.trim() !== "" && [...s].length <= max && !s.includes("\n");

/** The same checks as moth_core::update::validate_notes; returns the reason or null. */
export function notesProblem(n) {
  if (!n || typeof n !== "object") return "the release notes are not an object";
  if (!isVersion(n.version)) return "the release notes name no valid version";
  if (!isDate(n.date)) return `"${n.date}" is not a date (YYYY-MM-DD)`;
  if (!oneLine(n.summary, 140)) return "the summary must be one line of 1 to 140 characters";
  if (!Array.isArray(n.changes) || n.changes.length < 1 || n.changes.length > 12) return "a release lists 1 to 12 changes";
  const bad = n.changes.find((c) => !oneLine(c, 200));
  if (bad !== undefined) return `a change must be one line of 1 to 200 characters: "${bad}"`;
  if (n.sections === undefined) return null;
  if (!Array.isArray(n.sections) || n.sections.length > 8) return "a release has at most 8 sections";
  for (const s of n.sections) {
    if (!oneLine(s?.title, 40)) return "a section title must be one line of 1 to 40 characters";
    if (!Array.isArray(s.changes) || s.changes.length < 1 || s.changes.length > 12) return `the section "${s.title}" lists 1 to 12 changes`;
    const badIn = s.changes.find((c) => !oneLine(c, 200));
    if (badIn !== undefined) return `a change must be one line of 1 to 200 characters: "${badIn}"`;
  }
  if (n.sections.length > 0) {
    const order = (list) => [...list].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    const flat = order(n.changes);
    const grouped = order(n.sections.flatMap((s) => s.changes));
    if (flat.length !== grouped.length || flat.some((c, i) => c !== grouped[i])) return "the sections must hold exactly the release's changes, each once";
  }
  return null;
}

export function readNotes(version, root = repoRoot) {
  let notes;
  try {
    notes = JSON.parse(readFileSync(path.join(root, "release-notes", `${version}.json`), "utf8"));
  } catch {
    fail(`release-notes/${version}.json is missing or not JSON`);
  }
  const problem = notesProblem(notes);
  if (problem) fail(`release-notes/${version}.json: ${problem}`);
  if (notes.version !== version) fail(`release-notes/${version}.json names version ${notes.version}`);
  const { date, summary, changes, sections } = notes;
  return { version: notes.version, date, summary, changes, ...(sections?.length ? { sections } : {}) };
}

/** The version a tag releases, after checking it against every place the tree states the version. */
export function checkTag(tag, root = repoRoot) {
  const m = /^v(.+)$/.exec(tag ?? "");
  if (!m || !isVersion(m[1])) fail(`"${tag}" is not a version tag (v1.2.3)`);
  const version = m[1];
  const read = (rel) => readFileSync(path.join(root, rel), "utf8");
  const tauri = JSON.parse(read("src-tauri/tauri.conf.json")).version;
  const cargo = /^version\s*=\s*"([^"]+)"/m.exec(read("src-tauri/Cargo.toml"))?.[1];
  const app = JSON.parse(read("app/package.json")).version;
  for (const [where, v] of [["src-tauri/tauri.conf.json", tauri], ["src-tauri/Cargo.toml", cargo], ["app/package.json", app]]) {
    if (v !== version) fail(`${where} says ${v ?? "no version"}, the tag says ${version}`);
  }
  readNotes(version, root);
  if (!read("moth-core/src/update.rs").includes(`include_str!("../../release-notes/${version}.json")`)) {
    fail(`moth-core/src/update.rs does not embed release-notes/${version}.json (EMBEDDED_NOTES)`);
  }
  return version;
}

export function assetOf(kind, file, baseUrl) {
  if (!KINDS.includes(kind)) fail(`"${kind}" is not an install kind (${KINDS.join(", ")})`);
  const size = statSync(file).size;
  if (size === 0 || size > MAX_INSTALLER_BYTES) fail(`${path.basename(file)} has an impossible size (${size} bytes)`);
  const sha256 = createHash("sha256").update(readFileSync(file)).digest("hex");
  return { kind, url: `${baseUrl.replace(/\/+$/, "")}/${encodeURIComponent(path.basename(file))}`, sha256, size };
}

/** The manifest text, checked against the rules parse_manifest applies. */
export function manifestText({ version, notes, assets }) {
  if (!isVersion(version)) fail(`"${version}" is not a version`);
  if (notes.version !== version) fail("the release notes belong to another version");
  if (assets.length === 0) fail("a release needs at least one installer");
  const kinds = assets.map((a) => a.kind);
  if (new Set(kinds).size !== kinds.length) fail("two installers of the same kind");
  for (const a of assets) {
    if (!a.url.startsWith("https://")) fail("an installer address is not https");
    if (!/^[0-9a-f]{64}$/.test(a.sha256)) fail("an installer checksum is not a sha256");
  }
  const text = `${JSON.stringify({ version, assets, notes }, null, 2)}\n`;
  if (Buffer.byteLength(text) > MAX_MANIFEST_BYTES) fail("the manifest is larger than 64 KiB; the app would refuse it");
  return text;
}

/** The release page text for a written manifest. */
export function releaseBody(manifest) {
  const mib = (bytes) => `${(bytes / 1048576).toFixed(1)} MiB`;
  const name = (url) => decodeURIComponent(url.split("/").pop());
  return [
    manifest.notes.summary,
    "",
    ...manifest.notes.changes.map((c) => `- ${c}`),
    "",
    "| File | Size | SHA-256 |",
    "|---|---|---|",
    ...manifest.assets.map((a) => `| ${name(a.url)} | ${mib(a.size)} | \`${a.sha256}\` |`),
    "",
    "The installers are not code-signed yet. Check a download against `SHA256SUMS.txt`.",
    "",
  ].join("\n");
}

function flags(args) {
  const out = { asset: [] };
  for (let i = 0; i < args.length; i += 2) {
    const name = args[i];
    const value = args[i + 1];
    if (!name?.startsWith("--") || value === undefined || value.startsWith("--")) fail(`${name ?? "a flag"} needs a value`);
    const key = name.slice(2);
    if (key === "asset") out.asset.push(value);
    else out[key] = value;
  }
  return out;
}

export function main(argv, out = (s) => console.log(s), root = repoRoot) {
  const [command, ...rest] = argv;
  switch (command) {
    case "check-tag":
      return out(checkTag(rest[0], root));
    case "write": {
      const f = flags(rest);
      if (!f.version || !f["base-url"] || !f.out) fail("write needs --version, --base-url and --out");
      if (!f["base-url"].startsWith("https://")) fail("--base-url must be https");
      const assets = f.asset.map((spec) => {
        const eq = spec.indexOf("=");
        if (eq < 1) fail(`--asset ${spec}: use <kind>=<file>`);
        return assetOf(spec.slice(0, eq), spec.slice(eq + 1), f["base-url"]);
      });
      writeFileSync(f.out, manifestText({ version: f.version, notes: readNotes(f.version, root), assets }));
      return out(`Wrote ${f.out}`);
    }
    case "body": {
      const f = flags(rest);
      if (!f.manifest || !f.out) fail("body needs --manifest and --out");
      writeFileSync(f.out, releaseBody(JSON.parse(readFileSync(f.manifest, "utf8"))));
      return out(`Wrote ${f.out}`);
    }
    default:
      fail("use check-tag, write or body (see the top of this file)");
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (e) {
    console.error(`release_manifest: ${e instanceof Refusal ? e.message : e?.message ?? "failed"}`);
    process.exit(1);
  }
}
