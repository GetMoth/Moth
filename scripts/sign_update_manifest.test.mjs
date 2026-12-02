// Tests for the update-manifest signing tool. Every key here is a throwaway made in the test.
import assert from "node:assert/strict";
import { generateKeyPairSync } from "node:crypto";
import { mkdtempSync, readFileSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { compiledKey, insideRepo, main, publicHexOf, signManifest, verifyManifest } from "./sign_update_manifest.mjs";

const throwawaySeed = () => Buffer.from(generateKeyPairSync("ed25519").privateKey.export({ format: "jwk" }).d, "base64url");

test("a signature verifies for the exact bytes and the right key only", () => {
  const seed = throwawaySeed();
  const manifest = Buffer.from('{"version":"0.2.0"}');
  const sig = signManifest(manifest, seed);
  assert.equal(Buffer.from(sig, "base64url").length, 64);
  assert.ok(verifyManifest(manifest, `${sig}\n`, publicHexOf(seed)));
  assert.ok(!verifyManifest(Buffer.from('{"version":"0.2.1"}'), sig, publicHexOf(seed)));
  assert.ok(!verifyManifest(manifest, sig, publicHexOf(throwawaySeed())));
  assert.ok(!verifyManifest(manifest, "not a signature", publicHexOf(seed)));
});

test("the same scheme as moth_core::update::sign_manifest (shared vector, all-0x11 seed)", () => {
  const seed = Buffer.alloc(32, 0x11);
  assert.equal(publicHexOf(seed), "d04ab232742bb4ab3a1368bd4615e4e6d0224ab71a016baf8520a332c9778737");
  assert.equal(signManifest(Buffer.from('{"version":"0.2.0"}'), seed), "zVwedqyhjZihTzKMX-g5jKILZdkLeIqXjnVdLddV5LJVMYkMWCQpk4s0qgGVHONYRai5ilVyHBODekrtqdCLDg");
});

test("keygen writes the seed outside the repo with mode 600, prints only the public key and never overwrites", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "moth-sign-"));
  const file = path.join(dir, "update.seed");
  const lines = [];
  main(["keygen", "--out", file], {}, (s) => lines.push(s));
  const seedHex = readFileSync(file, "utf8").trim();
  assert.match(seedHex, /^[0-9a-f]{64}$/);
  assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.ok(!lines.join("\n").includes(seedHex), "the seed is never printed");
  assert.ok(lines.some((l) => l.includes(publicHexOf(Buffer.from(seedHex, "hex")))));
  assert.throws(() => main(["keygen", "--out", file], {}, () => {}), /already exists/);
  assert.throws(() => main(["keygen", "--out", path.join(process.cwd(), "scripts", "x.seed")], {}, () => {}), /inside the repository/);
});

test("signing refuses a seed inside the repo and a seed that is not the compiled key", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "moth-sign-"));
  const manifest = path.join(dir, "manifest.json");
  writeFileSync(manifest, '{"version":"0.2.0"}');
  assert.throws(() => main(["sign", manifest, "--seed-file", "scripts/x.seed"], {}, () => {}), /inside the repository/);
  const seed = throwawaySeed();
  assert.throws(() => main(["sign", manifest], { MOTH_UPDATE_SEED: seed.toString("hex") }, () => {}), /not the one compiled/);
  assert.throws(() => main(["sign", manifest], {}, () => {}), /give the seed/);
});

test("verify checks a .sig against a given key", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "moth-sign-"));
  const manifest = path.join(dir, "manifest.json");
  writeFileSync(manifest, '{"version":"0.2.0"}');
  const seed = throwawaySeed();
  writeFileSync(`${manifest}.sig`, signManifest(readFileSync(manifest), seed));
  const out = [];
  main(["verify", manifest, "--key", publicHexOf(seed)], {}, (s) => out.push(s));
  assert.deepEqual(out, ["The signature matches."]);
  assert.throws(() => main(["verify", manifest, "--key", publicHexOf(throwawaySeed())], {}, () => {}), /does not match/);
});

test("the compiled key is read from the source and the placeholder counts as none", () => {
  assert.equal(compiledKey('pub const UPDATE_PUBLIC_KEY: &str = "PLACEHOLDER-no-update-key-yet";'), null);
  assert.equal(compiledKey(`pub const UPDATE_PUBLIC_KEY: &str = "${"AB".repeat(32)}";`), "ab".repeat(32));
  assert.ok(insideRepo("moth-core/src/update.rs") && !insideRepo(os.tmpdir()));
});
