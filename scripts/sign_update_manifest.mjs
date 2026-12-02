#!/usr/bin/env node
// Signs Moth's update manifest with the update key (Ed25519), and makes that key once.
// The scheme is moth_core::update (sign_manifest / verify_manifest): the signature covers
// "moth-update-manifest-1\n" followed by the manifest's exact bytes, and is written as base64url
// without padding to `<manifest>.sig`, next to the manifest. See src-tauri/README.md "Updates".
//
//   node scripts/sign_update_manifest.mjs keygen --out <seed file outside the repo>
//       Makes a new key, writes the 32-byte seed as hex to the file (mode 600, never overwritten)
//       and prints only the public key line to paste into moth-core/src/update.rs.
//   node scripts/sign_update_manifest.mjs sign <manifest.json> [--seed-file <path>]
//       Writes <manifest.json>.sig. The seed comes from --seed-file, else the file named by
//       MOTH_UPDATE_SEED_FILE, else 64 hex digits in MOTH_UPDATE_SEED (for a CI secret).
//       Refuses a seed file inside this repository, and a seed whose public key is not the one
//       compiled into moth-core/src/update.rs (an app built from this tree would refuse the signature).
//   node scripts/sign_update_manifest.mjs pubkey [--seed-file <path>]
//       Prints the public key of the seed.
//   node scripts/sign_update_manifest.mjs verify <manifest.json> [--key <64 hex>]
//       Checks <manifest.json>.sig against the compiled-in key (or --key).
//
// The seed is never printed or logged; error messages name files, never their contents.
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";
import { closeSync, existsSync, openSync, readFileSync, realpathSync, writeFileSync, writeSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const CONTEXT = Buffer.from("moth-update-manifest-1\n", "utf8");
export const MAX_MANIFEST_BYTES = 64 * 1024;
const PKCS8_PREFIX = Buffer.from("302e020100300506032b657004220420", "hex");
const SPKI_PREFIX = Buffer.from("302a300506032b6570032100", "hex");
const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const KEY_SOURCE = path.join(repoRoot, "moth-core/src/update.rs");

class Refusal extends Error {}

function fail(message) {
  throw new Refusal(message);
}

export function seedFromHex(text) {
  const hex = String(text).trim();
  if (!/^[0-9a-fA-F]{64}$/.test(hex)) fail("the seed is not 64 hex digits");
  return Buffer.from(hex, "hex");
}

export function privateKeyOf(seed) {
  return createPrivateKey({ key: Buffer.concat([PKCS8_PREFIX, seed]), format: "der", type: "pkcs8" });
}

export function publicHexOf(seed) {
  const der = createPublicKey(privateKeyOf(seed)).export({ format: "der", type: "spki" });
  return Buffer.from(der.subarray(SPKI_PREFIX.length)).toString("hex");
}

/** The signature text for these exact manifest bytes. */
export function signManifest(manifest, seed) {
  return sign(null, Buffer.concat([CONTEXT, manifest]), privateKeyOf(seed)).toString("base64url");
}

export function verifyManifest(manifest, sigText, publicHex) {
  if (!/^[0-9a-f]{64}$/i.test(publicHex)) return false;
  const key = createPublicKey({ key: Buffer.concat([SPKI_PREFIX, Buffer.from(publicHex, "hex")]), format: "der", type: "spki" });
  const sig = Buffer.from(String(sigText).trim(), "base64url");
  return sig.length === 64 && verify(null, Buffer.concat([CONTEXT, manifest]), key, sig);
}

/** The key compiled into the app, or null while it is the placeholder. */
export function compiledKey(source = readFileSync(KEY_SOURCE, "utf8")) {
  const m = /pub const UPDATE_PUBLIC_KEY: &str = "([^"]*)";/.exec(source);
  return m && /^[0-9a-f]{64}$/i.test(m[1]) ? m[1].toLowerCase() : null;
}

/** Whether `file` lies inside `root` (after following links where they exist). */
export function insideRepo(file, root = repoRoot) {
  const real = (p) => {
    try {
      return realpathSync(p);
    } catch {
      return path.join(real(path.dirname(p)), path.basename(p));
    }
  };
  const rel = path.relative(real(root), real(path.resolve(file)));
  return rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel));
}

function flag(args, name) {
  const i = args.indexOf(name);
  if (i < 0) return undefined;
  const value = args[i + 1];
  if (!value || value.startsWith("--")) fail(`${name} needs a value`);
  args.splice(i, 2);
  return value;
}

function readSeed(args, env) {
  const file = flag(args, "--seed-file") ?? env.MOTH_UPDATE_SEED_FILE;
  if (file) {
    if (insideRepo(file)) fail("the seed file is inside the repository; keep it outside");
    if (!existsSync(file)) fail(`no seed file at ${file}`);
    return seedFromHex(readFileSync(file, "utf8"));
  }
  if (env.MOTH_UPDATE_SEED) return seedFromHex(env.MOTH_UPDATE_SEED);
  fail("give the seed with --seed-file, MOTH_UPDATE_SEED_FILE or MOTH_UPDATE_SEED");
}

function readManifest(file) {
  if (!file) fail("name the manifest file");
  const bytes = readFileSync(file);
  if (bytes.length > MAX_MANIFEST_BYTES) fail("the manifest is larger than 64 KiB; the app would refuse it");
  let parsed;
  try {
    parsed = JSON.parse(bytes.toString("utf8"));
  } catch {
    fail("the manifest is not JSON");
  }
  if (!parsed || typeof parsed.version !== "string") fail("the manifest names no version");
  return bytes;
}

function keygen(args, out) {
  const file = flag(args, "--out");
  if (!file) fail("keygen needs --out <seed file outside the repository>");
  if (insideRepo(file)) fail("the seed file would be inside the repository; pick a path outside it");
  if (existsSync(file)) fail(`${file} already exists; keygen never overwrites a seed`);
  const jwk = generateKeyPairSync("ed25519").privateKey.export({ format: "jwk" });
  const seed = Buffer.from(jwk.d, "base64url");
  const fd = openSync(file, "wx", 0o600);
  try {
    writeSync(fd, `${seed.toString("hex")}\n`);
  } finally {
    closeSync(fd);
  }
  out(`Seed written to ${file} (keep it offline and backed up; it is never printed).`);
  out("Paste this line into moth-core/src/update.rs:");
  out(`pub const UPDATE_PUBLIC_KEY: &str = "${publicHexOf(seed)}";`);
}

export function main(argv, env = process.env, out = (s) => console.log(s)) {
  const [command, ...rest] = argv;
  const args = [...rest];
  switch (command) {
    case "keygen":
      return keygen(args, out);
    case "pubkey":
      return out(publicHexOf(readSeed(args, env)));
    case "sign": {
      const seed = readSeed(args, env);
      const file = args[0];
      const manifest = readManifest(file);
      const compiled = compiledKey();
      if (publicHexOf(seed) !== compiled) fail("this seed's public key is not the one compiled into moth-core/src/update.rs; the app would refuse the signature");
      const sig = signManifest(manifest, seed);
      writeFileSync(`${file}.sig`, `${sig}\n`);
      return out(`Signed: ${file}.sig`);
    }
    case "verify": {
      const key = flag(args, "--key") ?? compiledKey();
      if (!key) fail("the compiled update key is still the placeholder; give --key");
      const file = args[0];
      const manifest = readManifest(file);
      if (!existsSync(`${file}.sig`)) fail(`no ${file}.sig`);
      if (!verifyManifest(manifest, readFileSync(`${file}.sig`, "utf8"), key)) fail("the signature does not match");
      return out("The signature matches.");
    }
    default:
      fail("use keygen, sign, pubkey or verify (see the top of this file)");
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (e) {
    console.error(`sign_update_manifest: ${e instanceof Refusal ? e.message : e?.message ?? "failed"}`);
    process.exit(1);
  }
}
