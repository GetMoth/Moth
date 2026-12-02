#!/usr/bin/env node
// Generates THIRD_PARTY_NOTICES.md: every third-party component Moth ships, its licence, its copyright
// lines and the licence texts, plus a GPL-3.0 compatibility check.
//
// Sources:
// - Rust: `cargo metadata --locked` for moth-core and src-tauri, once per target in deny.toml's
//   [graph] targets, keeping only normal (non-dev, non-build) dependencies reachable from the crate.
//   Licence texts come from each crate's source folder in the cargo registry.
// - npm: production packages in app/package-lock.json (worker/ and worker-licences/ must have no runtime
//   dependencies; website/ has no package.json). Texts come from app/node_modules (run `npm ci` first).
// - Assets that no package manifest describes (fonts copied into website/, store logos, Android libraries)
//   are listed in ASSETS and ANDROID below; keep those lists in step with the tree.
//
// Usage: node scripts/third_party_notices.mjs            writes THIRD_PARTY_NOTICES.md
//        node scripts/third_party_notices.mjs --check    exits 1 when the committed file is out of date
// Exit 2 when a component's licence is unknown or not compatible with GPL-3.0 (the file is still written,
// with the problem listed at the top).

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(ROOT, "THIRD_PARTY_NOTICES.md");
const CRATES = ["moth-core", "src-tauri"];
const NPM_PROJECT = "app";
const NPM_NO_RUNTIME_DEPS = ["worker", "worker-licences"];

// SPDX ids whose terms let the code be combined with GPL-3.0 code (FSF list of GPL-compatible licences).
const GPL3_COMPATIBLE = new Set([
  "MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0",
  "Unicode-DFS-2016", "MPL-2.0", "CC0-1.0", "0BSD", "BSL-1.0", "Unlicense", "CDLA-Permissive-2.0",
  "BlueOak-1.0.0", "NCSA", "X11", "WTFPL", "bzip2-1.0.6", "Python-2.0", "LGPL-2.1-or-later",
  "LGPL-3.0-only", "LGPL-3.0-or-later", "GPL-3.0-only", "GPL-3.0-or-later", "GPL-2.0-or-later",
]);
// Fonts under the OFL are separate works bundled with the program (OFL section 2 allows that); the
// licence and copyright must travel with them and the Reserved Font Names must not be reused on changes.
const SEPARATE_WORK = new Set(["OFL-1.1"]);
const EXCEPTIONS = new Set(["LLVM-exception"]);

// Shipped assets that no manifest above describes.
const ASSETS = [
  {
    what: "Unbounded (font)", licence: "OFL-1.1", from: "@fontsource/unbounded",
    shipped: "app bundle; website/public/fonts/unbounded-latin-600-normal.woff2",
  },
  {
    what: "Instrument Sans (font)", licence: "OFL-1.1", from: "@fontsource/instrument-sans",
    shipped: "app bundle; website/public/fonts/instrument-sans-latin-{400,500,600}-normal.woff2",
  },
  {
    what: "Geist Mono (font)", licence: "OFL-1.1", from: "@fontsource/geist-mono",
    shipped: "app bundle; website/public/fonts/geist-mono-latin-500-normal.woff2",
  },
  { what: "Onest (font, fallback for headings and body text)", licence: "OFL-1.1", from: "@fontsource-variable/onest", shipped: "app bundle" },
  { what: "Noto Sans Arabic, Hebrew, JP, KR, SC (fonts, script fallbacks)", licence: "OFL-1.1", from: "@fontsource-variable/noto-sans-*", shipped: "app bundle" },
  { what: "Phosphor Icons 2.1.1 (icon font and the hand/generic logo glyphs)", licence: "MIT", from: "@phosphor-icons/web", shipped: "app bundle; app/src/brand/logos/{hand,generic}.svg" },
  {
    what: "Store and platform marks (Steam, Steam Deck, GOG, Epic Games, PlayStation, Xbox, Nintendo Switch, Windows, Android, Google Play)",
    licence: "CC0-1.0", from: "Simple Icons 16.35.0 and 11.14.0 (app/README.md)",
    shipped: "app/src/brand/logos/*.svg",
    note: "The SVG files are CC0; the marks themselves are trademarks of their owners, used only to name the store a game comes from.",
  },
];

// Android libraries from src-tauri/gen/android/app/build.gradle.kts (`implementation(...)` lines).
// Their transitive AndroidX dependencies are Apache-2.0 as well.
const ANDROID_LICENCES = [
  [/^androidx\./, "Apache-2.0"],
  [/^com\.google\.android\.material:/, "Apache-2.0"],
  [/^com\.google\.android\.gms:/, "LicenseRef-Android-SDK-and-Google-APIs-Terms"],
];

// Android libraries conveyed under the GPL-3.0 section 7 additional permission in LICENSE-EXCEPTION.md
// (decided 2026-11-24): listed with the permission instead of flagged as a problem.
const ANDROID_PERMITTED = [/^com\.google\.android\.gms:/];
export const permittedAndroid = (coord) => ANDROID_PERMITTED.some((r) => r.test(coord));

// ---------------------------------------------------------------------------------------------
// SPDX expressions

function tokens(expr) {
  return expr.replace(/\//g, " OR ").replace(/\(/g, " ( ").replace(/\)/g, " ) ").split(/\s+/).filter(Boolean);
}

// Returns "ok", "separate" (OFL font bundled as a separate work) or "bad"/"unknown", for an SPDX expression.
export function gplVerdict(expr) {
  if (!expr) return "unknown";
  const t = tokens(expr.trim());
  let i = 0;
  const rank = { ok: 3, separate: 2, unknown: 1, bad: 0 };
  const best = (a, b) => (rank[a] >= rank[b] ? a : b);
  const worst = (a, b) => (rank[a] <= rank[b] ? a : b);
  function atom() {
    if (t[i] === "(") { i++; const v = or(); i++; return v; }
    let id = t[i++] ?? "";
    if (t[i] === "WITH") { i++; const exc = t[i++]; if (!EXCEPTIONS.has(exc)) return "unknown"; }
    id = id.replace(/\+$/, "-or-later");
    if (GPL3_COMPATIBLE.has(id)) return "ok";
    if (SEPARATE_WORK.has(id)) return "separate";
    if (/^(GPL-2\.0(-only)?|LGPL-2\.0.*|Apache-1\.[01]|BSD-4-Clause|EPL-1\.0|MPL-1\.[01]|CDDL-1\.[01]|SSPL-1\.0|BUSL-1\.1|JSON|CC-BY-NC.*|LicenseRef-.*)$/.test(id)) return "bad";
    return "unknown";
  }
  function and() { let v = atom(); while (t[i] === "AND") { i++; v = worst(v, atom()); } return v; }
  function or() { let v = and(); while (t[i] === "OR") { i++; v = best(v, and()); } return v; }
  return or();
}

// ---------------------------------------------------------------------------------------------
// Licence texts

const LICENCE_FILE = /^(licen[cs]e|copying|notice|copyright|unlicense|ofl)([-._].*)?$/i;

function licenceFiles(dir, explicit) {
  const found = new Set();
  if (explicit && existsSync(join(dir, explicit))) found.add(join(dir, explicit));
  const walk = (d, depth) => {
    for (const name of readdirSync(d).sort()) {
      const p = join(d, name);
      const s = statSync(p);
      if (s.isDirectory()) {
        if (depth === 0 && /^licen[cs]es?$/i.test(name)) walk(p, depth + 1);
      } else if (LICENCE_FILE.test(name) && !/\.(rs|js|ts|json|toml|html|css|spdx)$/i.test(name) && s.size < 200_000) {
        found.add(p);
      }
    }
  };
  if (existsSync(dir)) walk(dir, 0);
  return [...found].sort();
}

const COPYRIGHT = /(copyright\b|\(c\)\s*\d|©)/i;

function splitText(raw) {
  const text = raw.replace(/\r\n?/g, "\n").replace(/\t/g, "    ").trimEnd();
  const lines = text.split("\n");
  const copyright = [];
  const body = [];
  for (const line of lines) {
    // Lines that state who holds the copyright, not the licence's own wording ("Copyright [yyyy] [name]",
    // "the above copyright notice", "COPYRIGHT HOLDERS").
    if (COPYRIGHT.test(line) && /\d{4}|©|\(c\)/i.test(line) && !/\[yyyy\]|\{yyyy\}|<year>/i.test(line) && line.trim().length < 300) {
      copyright.push(line.trim());
    } else {
      body.push(line);
    }
  }
  const norm = body.join("\n").replace(/\s+/g, " ").trim();
  return { copyright, body: body.join("\n").replace(/^\n+/, "").trimEnd(), key: createHash("sha256").update(norm).digest("hex") };
}

// ---------------------------------------------------------------------------------------------
// Rust

function denyTargets() {
  const toml = readFileSync(join(ROOT, "deny.toml"), "utf8");
  const m = toml.match(/\[graph\][^[]*?targets\s*=\s*\[([^\]]*)\]/s);
  if (!m) throw new Error("deny.toml has no [graph] targets");
  return [...m[1].matchAll(/"([^"]+)"/g)].map((x) => x[1]);
}

function rustPackages() {
  const out = new Map(); // id -> {name, version, license, repo, dir, licenseFile, usedBy:Set, targets:Set}
  for (const crate of CRATES) {
    for (const target of denyTargets()) {
      const json = execFileSync("cargo", [
        "metadata", "--format-version", "1", "--locked", "--manifest-path", join(ROOT, crate, "Cargo.toml"),
        "--filter-platform", target,
      ], { maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "inherit"] }).toString();
      const meta = JSON.parse(json);
      const pkgs = new Map(meta.packages.map((p) => [p.id, p]));
      const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
      const members = new Set(meta.workspace_members);
      const seen = new Set();
      const stack = [meta.resolve.root ?? meta.workspace_members[0]];
      while (stack.length) {
        const id = stack.pop();
        if (seen.has(id)) continue;
        seen.add(id);
        for (const d of nodes.get(id)?.deps ?? []) {
          if (d.dep_kinds.some((k) => k.kind === null)) stack.push(d.pkg);
        }
      }
      for (const id of seen) {
        const p = pkgs.get(id);
        if (members.has(id) || p.source === null) continue; // moth-core / src-tauri themselves
        const key = `${p.name}@${p.version}`;
        if (!out.has(key)) {
          out.set(key, {
            name: p.name, version: p.version, license: p.license ?? (p.license_file ? `see ${p.license_file}` : null),
            repo: p.repository ?? p.homepage ?? "", dir: dirname(p.manifest_path), licenseFile: p.license_file,
            usedBy: new Set(), targets: new Set(),
          });
        }
        out.get(key).usedBy.add(crate);
        out.get(key).targets.add(target);
      }
    }
  }
  return [...out.values()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version, undefined, { numeric: true }));
}

// ---------------------------------------------------------------------------------------------
// npm

function npmPackages() {
  for (const p of NPM_NO_RUNTIME_DEPS) {
    const pkg = JSON.parse(readFileSync(join(ROOT, p, "package.json"), "utf8"));
    if (Object.keys(pkg.dependencies ?? {}).length) throw new Error(`${p}/package.json has runtime dependencies; add it to this script`);
  }
  const lock = JSON.parse(readFileSync(join(ROOT, NPM_PROJECT, "package-lock.json"), "utf8"));
  const list = [];
  for (const [path, e] of Object.entries(lock.packages)) {
    if (!path || e.dev || e.devOptional) continue;
    const name = path.replace(/^.*node_modules\//, "");
    const dir = join(ROOT, NPM_PROJECT, path);
    if (!existsSync(join(dir, "package.json"))) throw new Error(`${NPM_PROJECT}/${path} is not installed; run npm --prefix ${NPM_PROJECT} ci`);
    const installed = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    if (installed.version !== e.version) throw new Error(`${name}: lockfile says ${e.version}, node_modules has ${installed.version}; run npm --prefix ${NPM_PROJECT} ci`);
    const repo = typeof installed.repository === "string" ? installed.repository : installed.repository?.url ?? installed.homepage ?? "";
    list.push({ name, version: e.version, license: e.license ?? installed.license ?? null, repo: repo.replace(/^git\+/, ""), dir, licenseFile: null });
  }
  return list.sort((a, b) => a.name.localeCompare(b.name));
}

// ---------------------------------------------------------------------------------------------
// Android

function androidLibraries() {
  const gradle = readFileSync(join(ROOT, "src-tauri/gen/android/app/build.gradle.kts"), "utf8");
  return [...gradle.matchAll(/^\s*implementation\("([^"]+)"\)/gm)].map((m) => {
    const coord = m[1];
    const licence = ANDROID_LICENCES.find(([re]) => re.test(coord))?.[1] ?? null;
    return { coord, licence };
  });
}

// ---------------------------------------------------------------------------------------------
// Output

const esc = (s) => String(s ?? "").replace(/\|/g, "\\|");

function build() {
  const rust = rustPackages();
  const npm = npmPackages();
  const android = androidLibraries();
  const texts = new Map(); // key -> {body, users: [{label, copyright[]}]}
  const missing = [];
  const attach = (label, dir, licenseFile) => {
    const files = licenceFiles(dir, licenseFile);
    if (!files.length) { missing.push(label); return; }
    for (const f of files) {
      const { copyright, body, key } = splitText(readFileSync(f, "utf8"));
      if (!body.trim()) continue;
      if (!texts.has(key)) texts.set(key, { body, users: [] });
      const users = texts.get(key).users;
      const prev = users.find((u) => u.label === label);
      if (prev) prev.copyright.push(...copyright.filter((c) => !prev.copyright.includes(c)));
      else users.push({ label, copyright: [...new Set(copyright)] });
    }
  };
  for (const p of rust) attach(`${p.name} ${p.version}`, p.dir, p.licenseFile);
  for (const p of npm) attach(`${p.name} ${p.version} (npm)`, p.dir, null);

  const problems = [];
  for (const p of rust) {
    const v = gplVerdict(p.license);
    if (v === "bad" || v === "unknown") problems.push(`Rust crate \`${p.name} ${p.version}\`: licence \`${p.license ?? "none declared"}\` is ${v === "bad" ? "not compatible with GPL-3.0" : "unknown"}`);
  }
  for (const p of npm) {
    const v = gplVerdict(p.license);
    if (v === "bad" || v === "unknown") problems.push(`npm package \`${p.name} ${p.version}\`: licence \`${p.license ?? "none declared"}\` is ${v === "bad" ? "not compatible with GPL-3.0" : "unknown"}`);
  }
  for (const a of android) {
    if (permittedAndroid(a.coord)) continue;
    const v = gplVerdict(a.licence);
    if (v === "bad" || v === "unknown") problems.push(`Android library \`${a.coord}\`: licence \`${a.licence ?? "unknown"}\` is ${v === "bad" ? "proprietary, not GPL-3.0 compatible without an additional permission (see below)" : "unknown"}`);
  }

  const L = [];
  L.push("# Third-party notices", "");
  L.push("Moth is licensed under the GNU General Public License v3.0 (see `LICENSE`). It ships the third-party components");
  L.push("listed here, each under its own licence. This file is generated by `node scripts/third_party_notices.mjs` from");
  L.push("`moth-core/Cargo.lock`, `src-tauri/Cargo.lock`, `app/package-lock.json` and the Android Gradle file; do not edit it by hand.", "");
  L.push("## GPL-3.0 compatibility", "");
  if (problems.length) {
    L.push("Components whose licence is unknown or not compatible with GPL-3.0:", "");
    for (const p of problems) L.push(`- ${p}`);
  } else {
    L.push(android.some((a) => permittedAndroid(a.coord))
      ? "Every component's licence is compatible with GPL-3.0, except the Android libraries conveyed under the additional permission in `LICENSE-EXCEPTION.md` (see \"Android libraries\")."
      : "Every component's licence is compatible with GPL-3.0.");
  }
  L.push("");
  L.push("Fonts under the SIL Open Font License 1.1 are bundled as separate works, which the OFL allows; they keep their own");
  L.push("licence, and a changed font may not use the original's Reserved Font Name.", "");
  const counts = new Map();
  for (const p of [...rust, ...npm]) counts.set(p.license ?? "none declared", (counts.get(p.license ?? "none declared") ?? 0) + 1);
  L.push("| Licence (SPDX) | Components |", "|---|---|");
  for (const [k, n] of [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))) L.push(`| ${esc(k)} | ${n} |`);
  L.push("");

  L.push("## Fonts, icons and logos", "");
  L.push("| Asset | Licence | Source | Shipped in |", "|---|---|---|---|");
  for (const a of ASSETS) L.push(`| ${esc(a.what)} | ${a.licence} | ${esc(a.from)} | ${esc(a.shipped)} |`);
  L.push("");
  for (const a of ASSETS) if (a.note) L.push(`${a.note}`);
  L.push("The font and icon licence texts with their copyright lines are in \"Licence texts\" below, under their npm packages.", "");

  L.push("## Android libraries", "");
  L.push("From `src-tauri/gen/android/app/build.gradle.kts`, shipped in the APK only.", "");
  L.push("| Library | Licence |", "|---|---|");
  for (const a of android) L.push(`| \`${a.coord}\` | ${a.licence ?? "unknown"}${permittedAndroid(a.coord) ? ", under the additional permission in `LICENSE-EXCEPTION.md`" : ""} |`);
  L.push("");
  if (android.some((a) => /^LicenseRef-/.test(a.licence ?? ""))) {
    L.push("`com.google.android.gms:*` (Google Play services, used only for the pairing QR code scanner) is closed source,");
    L.push("under the Android Software Development Kit License and Google APIs Terms. Moth's copyright holder grants an additional");
    L.push("permission under GPL-3.0 section 7 to link and convey it (`LICENSE-EXCEPTION.md`). It keeps the APK off F-Droid until");
    L.push("the scanner is replaced with an open one (CameraX and ZXing), planned after the first release.", "");
  }

  L.push(`## Rust crates (${rust.length})`, "");
  L.push(`Normal dependencies of moth-core and src-tauri for the shipped targets (${denyTargets().join(", ")}).`, "");
  L.push("| Crate | Version | Licence | Used by | Source |", "|---|---|---|---|---|");
  for (const p of rust) L.push(`| ${esc(p.name)} | ${p.version} | ${esc(p.license ?? "none declared")} | ${[...p.usedBy].join(", ")} | ${esc(p.repo)} |`);
  L.push("");

  L.push(`## npm packages (${npm.length})`, "");
  L.push("Production dependencies of the frontend (`app/`). `worker/` and `worker-licences/` have no runtime dependencies;");
  L.push("`website/` is static files.", "");
  L.push("| Package | Version | Licence | Source |", "|---|---|---|---|");
  for (const p of npm) L.push(`| ${esc(p.name)} | ${p.version} | ${esc(p.license ?? "none declared")} | ${esc(p.repo)} |`);
  L.push("");

  L.push("## Licence texts", "");
  L.push("Each distinct licence text appears once, followed by the components that use it and their copyright lines.");
  if (missing.length) {
    L.push("These components ship no licence file of their own; the standard text of their declared licence applies:");
    L.push(missing.map((m) => `\`${m}\``).join(", ") + ".");
  }
  L.push("");
  const ordered = [...texts.values()].sort((a, b) => b.users.length - a.users.length || a.body.localeCompare(b.body));
  ordered.forEach((t, n) => {
    const first = t.body.split("\n").find((l) => l.trim())?.trim().slice(0, 80) ?? "";
    L.push(`### ${n + 1}. ${first.replace(/[#*_`]/g, "")}`, "");
    L.push("Used by:", "");
    for (const u of t.users.sort((a, b) => a.label.localeCompare(b.label))) {
      L.push(`- ${u.label}${u.copyright.length ? ": " + u.copyright.slice(0, 6).map(esc).join("; ") : ""}`);
    }
    L.push("", "```text", t.body.replace(/```/g, "'''"), "```", "");
  });
  return { text: L.join("\n").replace(/[ \t]+$/gm, "") + "\n", problems };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { text, problems } = build();
  if (process.argv.includes("--check")) {
    const old = existsSync(OUT) ? readFileSync(OUT, "utf8") : "";
    if (old !== text) { console.error("THIRD_PARTY_NOTICES.md is out of date; run node scripts/third_party_notices.mjs"); process.exit(1); }
    console.log("THIRD_PARTY_NOTICES.md is up to date");
  } else {
    writeFileSync(OUT, text);
    console.log(`wrote ${OUT} (${(text.length / 1024).toFixed(0)} KiB)`);
  }
  for (const p of problems) console.error(`licence: ${p}`);
  if (problems.length) process.exit(2);
}
