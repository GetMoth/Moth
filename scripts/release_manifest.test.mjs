import test, { after } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { assetOf, checkTag, isVersion, main, manifestText, notesProblem, releaseBody } from "./release_manifest.mjs";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const dir = mkdtempSync(join(tmpdir(), "moth-release-manifest-"));
after(() => rmSync(dir, { recursive: true, force: true }));

const notes = { version: "1.2.0", date: "2026-11-23", summary: "A test release.", changes: ["One change."] };

function tree(version = "1.2.0", { embed = true, notesVersion = version } = {}) {
  const root = mkdtempSync(join(dir, "tree-"));
  for (const d of ["src-tauri", "app", "release-notes", "moth-core/src"]) mkdirSync(join(root, d), { recursive: true });
  writeFileSync(join(root, "src-tauri/tauri.conf.json"), JSON.stringify({ version }));
  writeFileSync(join(root, "src-tauri/Cargo.toml"), `[package]\nname = "moth"\nversion = "${version}"\n`);
  writeFileSync(join(root, "app/package.json"), JSON.stringify({ version }));
  writeFileSync(join(root, `release-notes/${version}.json`), JSON.stringify({ ...notes, version: notesVersion }));
  writeFileSync(join(root, "moth-core/src/update.rs"), embed ? `[("${version}", include_str!("../../release-notes/${version}.json"))]` : "[]");
  return root;
}

function file(name, text) {
  const p = join(dir, name);
  writeFileSync(p, text);
  return p;
}

test("versions follow moth_core::update::is_version", () => {
  for (const v of ["0.1.0", "1.2.3-beta.1", "10.0.0-rc-2"]) assert.ok(isVersion(v), v);
  for (const v of ["1.2", "v1.2.3", "1.2.3-", "1.2.3-a..b", "1.2.3.4", "1.2.x"]) assert.ok(!isVersion(v), v);
});

test("release notes pass the app's checks", () => {
  assert.equal(notesProblem(notes), null);
  assert.match(notesProblem({ ...notes, date: "2026-13-01" }), /not a date/);
  assert.match(notesProblem({ ...notes, summary: "two\nlines" }), /one line/);
  assert.match(notesProblem({ ...notes, changes: [] }), /1 to 12/);
  assert.match(notesProblem({ ...notes, changes: ["x".repeat(201)] }), /1 to 200/);
  assert.equal(notesProblem({ ...notes, sections: [{ title: "Steam", changes: ["One change."] }] }), null);
  assert.match(notesProblem({ ...notes, sections: [{ title: " ", changes: ["One change."] }] }), /section title/);
  assert.match(notesProblem({ ...notes, sections: [{ title: "Steam", changes: [] }] }), /1 to 12/);
  assert.match(notesProblem({ ...notes, sections: [{ title: "Steam", changes: [""] }] }), /1 to 200/);
});

test("sections hold exactly the flat changes, in any order", () => {
  const two = { ...notes, changes: ["One change.", "Two."] };
  assert.equal(notesProblem({ ...two, sections: [{ title: "Layout", changes: ["Two."] }, { title: "Steam", changes: ["One change."] }] }), null);
  assert.match(notesProblem({ ...two, sections: [{ title: "Steam", changes: ["One change."] }] }), /exactly the release's changes/);
  assert.match(notesProblem({ ...two, sections: [{ title: "Steam", changes: ["One change.", "Two.", "Three."] }] }), /exactly the release's changes/);
  assert.match(notesProblem({ ...two, sections: [{ title: "Steam", changes: ["One change.", "One change."] }] }), /exactly the release's changes/);
  assert.equal(notesProblem({ ...two, sections: [] }), null);
});

test("a tag must match every version in the tree and have embedded notes", () => {
  assert.equal(checkTag("v1.2.0", tree()), "1.2.0");
  assert.throws(() => checkTag("1.2.0", tree()), /not a version tag/);
  assert.throws(() => checkTag("v1.3.0", tree()), /says 1\.2\.0, the tag says 1\.3\.0/);
  assert.throws(() => checkTag("v1.2.0", tree("1.2.0", { embed: false })), /does not embed/);
  assert.throws(() => checkTag("v1.2.0", tree("1.2.0", { notesVersion: "1.1.0" })), /names version 1\.1\.0/);
});

test("the tag check passes on this tree's own version", () => {
  const version = JSON.parse(readFileSync(join(repoRoot, "src-tauri/tauri.conf.json"), "utf8")).version;
  assert.equal(checkTag(`v${version}`), version);
});

test("an asset carries the file's sha256, size and https address", () => {
  const a = assetOf("deb", file("Moth_1.2.0_amd64.deb", "moth"), "https://github.com/o/r/releases/download/v1.2.0/");
  assert.deepEqual(a, {
    kind: "deb",
    url: "https://github.com/o/r/releases/download/v1.2.0/Moth_1.2.0_amd64.deb",
    sha256: createHash("sha256").update("moth").digest("hex"),
    size: 4,
  });
  assert.throws(() => assetOf("msi", file("x.msi", "x"), "https://h/"), /not an install kind/);
  assert.throws(() => assetOf("deb", file("empty.deb", ""), "https://h/"), /impossible size/);
});

test("the manifest refuses what parse_manifest refuses", () => {
  const a = { kind: "deb", url: "https://h/x.deb", sha256: "a".repeat(64), size: 1 };
  assert.throws(() => manifestText({ version: "1.2.0", notes, assets: [] }), /at least one/);
  assert.throws(() => manifestText({ version: "1.2.0", notes, assets: [a, a] }), /same kind/);
  assert.throws(() => manifestText({ version: "1.2.0", notes, assets: [{ ...a, url: "http://h/x.deb" }] }), /not https/);
  assert.throws(() => manifestText({ version: "1.3.0", notes, assets: [a] }), /another version/);
  assert.throws(() => manifestText({ version: "1.2.0", notes, assets: [{ ...a, url: `https://h/${"z".repeat(70000)}` }] }), /64 KiB/);
});

// moth-core/tests/release_manifest.rs parses this file with moth_core::update::parse_manifest, so the
// shape written here is the shape the app reads. Regenerate it with MOTH_WRITE_FIXTURE=1 if the format changes.
test("the written manifest matches the fixture the app's parser reads", () => {
  const root = tree();
  const out = join(dir, "update-manifest.json");
  const base = "https://github.com/GetMoth/Moth/releases/download/v1.2.0";
  const lines = [];
  main(
    ["write", "--version", "1.2.0", "--base-url", base, "--out", out,
      "--asset", `windows_exe=${file("Moth_1.2.0_x64-setup.exe", "windows")}`,
      "--asset", `app_image=${file("Moth_1.2.0_amd64.AppImage", "appimage")}`,
      "--asset", `deb=${file("Moth_1.2.0_amd64.deb", "deb")}`],
    (s) => lines.push(s),
    root,
  );
  assert.deepEqual(lines, [`Wrote ${out}`]);
  const fixture = join(repoRoot, "moth-core/testdata/update_manifest_release.json");
  if (process.env.MOTH_WRITE_FIXTURE === "1") writeFileSync(fixture, readFileSync(out));
  assert.equal(readFileSync(out, "utf8"), readFileSync(fixture, "utf8"));
});

test("the release text lists the changes and each file's size and checksum", () => {
  const m = JSON.parse(readFileSync(join(repoRoot, "moth-core/testdata/update_manifest_release.json"), "utf8"));
  const body = releaseBody(m);
  assert.ok(body.startsWith("A test release.\n\n- One change.\n"));
  assert.ok(body.includes(`| Moth_1.2.0_amd64.deb | 0.0 MiB | \`${m.assets[2].sha256}\` |`));
  assert.ok(body.endsWith("`SHA256SUMS.txt`.\n"));
});
