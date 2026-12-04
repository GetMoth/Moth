import test, { after } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { assetOf, changelogEntry, checkTag, isNewer, isVersion, main, manifestText, markdownText, notesMarkdown, notesProblem, releaseBody, themeIds, withChangelogEntry } from "./release_manifest.mjs";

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
  for (const v of ["1.2", "v1.2.3", "1.2.3-", "1.2.3-a..b", "1.2.3.4", "1.2.x", "+1.2.3", "1.+2.3", "１.2.3"]) assert.ok(!isVersion(v), v);
  assert.ok(isVersion(`1.0.0-${"a".repeat(26)}`) && !isVersion(`1.0.0-${"a".repeat(27)}`), "capped at 32 characters like MAX_VERSION_LEN");
  assert.ok(isNewer("0.9.0", "0.10.0") && isNewer("1.0.0-rc1", "1.0.0") && !isNewer("1.0.0", "1.0.0-rc1") && !isNewer("1.2.0", "1.2.0") && !isNewer("x", "1.0.0"));
  assert.ok(isNewer("1.0.0-rc1", "1.0.0-rc2") && !isNewer("1.0.0-rc2", "1.0.0-rc1"), "pre-releases of one version order among themselves");
  assert.ok(isVersion("18446744073709551615.0.0") && !isVersion("18446744073709551616.0.0") && !isVersion("0.0.18446744073709551616"), "each part fits a u64, as in Rust");
});

// moth-core's versions_read_and_order_like_the_release_tool_by_the_shared_table reads the same file.
test("versions read and order like moth_core::update by the shared table", () => {
  const t = JSON.parse(readFileSync(join(repoRoot, "moth-core/testdata/version_order.json"), "utf8"));
  for (const v of t.valid) assert.ok(isVersion(v), JSON.stringify(v));
  for (const v of t.invalid) assert.ok(!isVersion(v), JSON.stringify(v));
  t.ascending.forEach((a, i) => t.ascending.forEach((b, j) => assert.equal(isNewer(a, b), j > i, `${b} newer than ${a}`)));
  for (const [a, b] of t.same) assert.ok(isVersion(a) && isVersion(b) && !isNewer(a, b) && !isNewer(b, a), `${a} = ${b}`);
  let text = null;
  for (const version of ["1.0.0-rc1", "0.9.0", "1.0.0-rc2", "1.0.0-rc.2", "1.0.0-rc.10"]) text = withChangelogEntry(text, { ...notes, version });
  assert.deepEqual(text.match(/^## \S+/gm), ["## 1.0.0-rc2", "## 1.0.0-rc1", "## 1.0.0-rc.10", "## 1.0.0-rc.2", "## 0.9.0"]);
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
  for (const bad of ["Fix\r# heading", "    four spaces", "\tTab start", "Trailing ", "\u3000Ideographic", "Fix\u0085"]) {
    assert.match(notesProblem({ ...notes, summary: bad }), /no space at either end/, JSON.stringify(bad));
    assert.match(notesProblem({ ...notes, changes: [bad] }), /no space at either end/, JSON.stringify(bad));
    assert.match(notesProblem({ ...notes, sections: [{ title: bad, changes: ["One change."] }] }), /no space at either end/, JSON.stringify(bad));
  }
  assert.equal(notesProblem({ ...notes, summary: "Two  spaces inside, \ufeffand a tab\there." }), null, "only the ends and line breaks are held, as in validate_notes");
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

const sectioned = {
  version: "1.3.0",
  date: "2026-12-20",
  summary: "A new theme and Steam fixes.",
  changes: ["Reef is here.", "Steam reconnects.", "Steam says why."],
  sections: [
    { title: "New theme: Reef", theme: "reef", changes: ["Reef is here."] },
    { title: "Steam", changes: ["Steam reconnects.", "Steam says why."] },
  ],
};

test("a section theme must be a theme whose card ships in the app", () => {
  assert.deepEqual(themeIds(), ["arctic", "cassette", "christmas", "coffee", "crt", "night", "paper", "polar", "reef", "sweetheart", "void"]);
  assert.equal(notesProblem(sectioned), null);
  const themed = (theme) => ({ ...sectioned, sections: [{ ...sectioned.sections[0], theme }, sectioned.sections[1]] });
  assert.equal(notesProblem(themed("crt")), null, "a paid theme's card ships too");
  for (const bad of ["halloween", "Reef", "", 5]) assert.match(notesProblem(themed(bad)), /not a theme Moth ships/, String(bad));
});

test("the notes read as Markdown the same way on the release page and in the changelog", () => {
  assert.equal(notesMarkdown(notes), "A test release.\n\n- One change.\n");
  assert.equal(
    notesMarkdown(sectioned),
    "A new theme and Steam fixes.\n\n### New theme: Reef\n\n- Reef is here.\n\n### Steam\n\n- Steam reconnects.\n- Steam says why.\n",
  );
  assert.equal(changelogEntry(sectioned), `## 1.3.0 (2026-12-20)\n\n${notesMarkdown(sectioned)}`);
  const body = releaseBody({ notes: sectioned, assets: [{ url: "https://h/Moth.deb", sha256: "b".repeat(64), size: 1048576 }] });
  assert.ok(body.startsWith(`${notesMarkdown(sectioned)}\n| File | Size | SHA-256 |`), body);
});

test("the changelog gets the newest entry first, starts itself when missing and never repeats an entry", () => {
  const first = withChangelogEntry(null, notes);
  assert.equal(first, `# Changelog\n\n${changelogEntry(notes)}`);
  const both = withChangelogEntry(first, sectioned);
  assert.equal(both, `# Changelog\n\n${changelogEntry(sectioned)}\n${changelogEntry(notes)}`);
  assert.equal(withChangelogEntry(both, sectioned), both, "a second run changes nothing");
  assert.equal(withChangelogEntry(withChangelogEntry(both, notes), sectioned), both, "re-running an older version keeps one entry each");
  const fixed = withChangelogEntry(both, { ...sectioned, summary: "Reworded." });
  assert.equal(fixed.match(/^## 1\.3\.0 /gm).length, 1, "an edited entry replaces the old one");
  assert.ok(fixed.includes("Reworded."));
  const intro = "# Changelog\n\nEvery release of Moth.\n";
  assert.equal(withChangelogEntry(intro, notes), `${intro}\n${changelogEntry(notes)}`, "text under the heading stays above the entries");
  assert.equal(withChangelogEntry(withChangelogEntry(intro, notes).replace(/\n/g, "\r\n"), notes), withChangelogEntry(intro, notes));
});

test("the changelog keeps newest first when an older version is written later, and re-writing a middle entry changes nothing", () => {
  const v = (version) => ({ ...notes, version, summary: `Release ${version}.` });
  let text = null;
  for (const version of ["1.0.0", "1.1.0", "1.0.1", "0.9.0", "1.1.0-rc1", "1.2.0"]) text = withChangelogEntry(text, v(version));
  assert.deepEqual(text.match(/^## \S+/gm), ["## 1.2.0", "## 1.1.0", "## 1.1.0-rc1", "## 1.0.1", "## 1.0.0", "## 0.9.0"]);
  for (const version of ["1.0.1", "1.1.0-rc1", "0.9.0", "1.2.0"]) assert.equal(withChangelogEntry(text, v(version)), text, `${version} again`);
  const edited = withChangelogEntry(text, { ...v("1.0.1"), summary: "Reworded." });
  assert.deepEqual(edited.match(/^## \S+/gm), text.match(/^## \S+/gm), "an edited middle entry stays where it was");
  assert.ok(edited.includes("Reworded.") && !edited.includes("Release 1.0.1."));
  const odd = "# Changelog\n\n## Unreleased\n\n- Soon.\n\n## 1.0.0 (2026-01-01)\n\nOld.\n";
  assert.deepEqual(withChangelogEntry(odd, v("1.1.0")).match(/^## \S+/gm), ["## Unreleased", "## 1.1.0", "## 1.0.0"], "a heading that is no version is never older");
});

test("release text is escaped so Markdown shows it as written", () => {
  assert.equal(markdownText("Plain text, 2.0 (beta)."), "Plain text, 2.0 (beta).");
  assert.equal(markdownText("## Not a heading"), "\\#\\# Not a heading");
  assert.equal(markdownText("1. Not a list"), "1\\. Not a list");
  assert.equal(markdownText("10) Not a list"), "10\\) Not a list");
  assert.equal(markdownText("- Not a bullet"), "\\- Not a bullet");
  assert.equal(markdownText("> Not a quote"), "\\> Not a quote");
  assert.equal(markdownText("<b>tag</b> & &amp;"), "\\<b\\>tag\\</b\\> & \\&amp;");
  assert.equal(markdownText("*a* _b_ `c` [d](e) |f| ~g~ \\"), "\\*a\\* \\_b\\_ \\`c\\` \\[d\\](e) \\|f\\| \\~g\\~ \\\\");
  const tricky = { ...notes, version: "1.4.0", summary: "## 9.9.9 fake", changes: ["- dash", "1. one"], sections: [{ title: "# Steam", changes: ["- dash", "1. one"] }] };
  assert.equal(notesMarkdown(tricky), "\\#\\# 9.9.9 fake\n\n### \\# Steam\n\n- \\- dash\n- 1\\. one\n");
  const log = withChangelogEntry(withChangelogEntry(null, notes), tricky);
  assert.deepEqual(log.match(/^## .*/gm), ["## 1.4.0 (2026-11-23)", "## 1.2.0 (2026-11-23)"], "a summary starting with ## opens no entry");
  assert.equal(withChangelogEntry(log, tricky), log);
});

// The round trip through markdown-it (CommonMark) these were taken from shows each as one paragraph, heading or item of
// exactly the app's one-line text (moth_core::update::one_line).
test("release text collapses whitespace like the app, so no break, tab or indent opens a block", () => {
  const cases = [
    ["    four spaces", "four spaces"],
    ["\tTab start", "Tab start"],
    ["  \t  - spaced dash", "\\- spaced dash"],
    ["Fix\r# h", "Fix \\# h"],
    ["Fix\r- item", "Fix - item"],
    ["Fix\r\n> q", "Fix \\> q"],
    ["Fix \r\r    code", "Fix code"],
    ["a  b", "a b"],
    ["x\u00a0\u00a0y", "x y"],
    ["\u3000# wide", "\\# wide"],
    ["a\u2028b ", "a b"],
    ["\ufeffkept", "\ufeffkept"],
  ];
  for (const [text, md] of cases) assert.equal(markdownText(text), md, JSON.stringify(text));
  assert.equal(notesMarkdown({ summary: "\tSummary", changes: ["    1. one"], sections: [{ title: "Fix\r---", changes: ["    1. one"] }] }), "Summary\n\n### Fix ---\n\n- 1\\. one\n");
});

test("the notes are checked against the themes of the tree they come from", () => {
  const root = tree("1.2.0");
  mkdirSync(join(root, "app/src/themes/cards"), { recursive: true });
  writeFileSync(join(root, "app/src/themes/cards/night.webp"), "");
  const reef = { ...notes, sections: [{ title: "Reef", theme: "reef", changes: ["One change."] }] };
  writeFileSync(join(root, "release-notes/1.2.0.json"), JSON.stringify(reef));
  assert.throws(() => main(["changelog", "--version", "1.2.0"], () => {}, root), /not a theme Moth ships/);
  writeFileSync(join(root, "release-notes/1.2.0.json"), JSON.stringify({ ...reef, sections: [{ ...reef.sections[0], theme: "night" }] }));
  main(["changelog", "--version", "1.2.0"], () => {}, root);
});

test("the changelog command writes from the release-notes file, once", () => {
  const root = tree();
  const lines = [];
  main(["changelog", "--version", "1.2.0"], (s) => lines.push(s), root);
  const file = join(root, "CHANGELOG.md");
  const text = readFileSync(file, "utf8");
  assert.equal(text, `# Changelog\n\n## 1.2.0 (2026-11-23)\n\nA test release.\n\n- One change.\n`);
  main(["changelog", "--version", "1.2.0"], (s) => lines.push(s), root);
  assert.equal(readFileSync(file, "utf8"), text);
  assert.deepEqual(lines, [`Wrote ${file}`, `${file} already has 1.2.0`]);
  const other = join(dir, "OTHER.md");
  main(["changelog", "--version", "1.2.0", "--file", other], () => {}, root);
  assert.equal(readFileSync(other, "utf8"), text);
  assert.throws(() => main(["changelog", "--version", "9.9.9"], () => {}, root), /missing/);
});
