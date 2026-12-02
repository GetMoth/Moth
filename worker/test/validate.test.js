import test from "node:test";
import assert from "node:assert/strict";
import { parseBundle, fingerprint, publicSummary, summaryCode, checkRequest, shouldOpenIssue, ipGroup, maxBodyBytes } from "../src/validate.js";

const good = {
  schema_version: 1,
  kind: "sync_failed",
  app_version: "0.9.2",
  os: "linux",
  step: "drive_upload",
  summary: "Upload to Google Drive failed.",
};
const enc = (o) => new TextEncoder().encode(JSON.stringify(o));

test("accepts a valid bundle", () => {
  const r = parseBundle(enc(good));
  assert.equal(r.error, undefined);
  assert.equal(r.meta.kind, "sync_failed");
});

test("rejects unknown schema version, bad fields, non-objects", () => {
  assert.equal(parseBundle(enc({ ...good, schema_version: 2 })).error.error, "unsupported_schema_version");
  assert.equal(parseBundle(enc({ ...good, kind: "has space" })).error.error, "invalid_kind");
  assert.equal(parseBundle(enc({ ...good, summary: "" })).error.error, "invalid_summary");
  assert.equal(parseBundle(enc([1])).error.error, "bundle_must_be_object");
  assert.equal(parseBundle(new TextEncoder().encode("{nope")).error.error, "invalid_json");
});

test("rejects executables and oversized strings", () => {
  assert.equal(parseBundle(new Uint8Array([0x4d, 0x5a, 0, 0])).error.error, "executable_content_rejected");
  assert.equal(parseBundle(new Uint8Array([0x7f, 0x45, 0x4c, 0x46])).error.error, "executable_content_rejected");
  assert.equal(parseBundle(enc({ ...good, blob: "x".repeat(20001) })).error.error, "string_too_long");
});

test("fingerprint is stable and sensitive to each input", async () => {
  const a = await fingerprint(good);
  assert.equal(a, await fingerprint({ ...good, summary: "different" }));
  assert.notEqual(a, await fingerprint({ ...good, step: "other" }));
  assert.notEqual(a, await fingerprint({ ...good, app_version: "0.9.3" }));
  assert.notEqual(a, await fingerprint({ ...good, kind: "x" }));
  assert.notEqual(a, await fingerprint({ ...good, schema_version: 2 }));
});

test("public summary strips links, mentions and markup", () => {
  const s = publicSummary("see https://evil.example/x @maintainer <b>hi</b> `code`");
  assert.ok(!s.includes("https://"));
  assert.ok(!s.includes("@m"));
  assert.ok(!/[<>`]/.test(s));
});

test("request checks", () => {
  const req = (method, type, len) =>
    new Request("https://x/v1/report", { method, headers: { "content-type": type, "content-length": String(len) } });
  assert.equal(checkRequest(req("GET", "application/json", 5), 100).status, 405);
  assert.equal(checkRequest(req("POST", "text/plain", 5), 100).status, 415);
  assert.equal(checkRequest(req("POST", "application/json", 500), 100).status, 413);
  assert.equal(checkRequest(req("POST", "application/json", 50), 100), null);
});

test("issues open only for known kinds and semver versions", () => {
  assert.equal(shouldOpenIssue({ kind: "crash", app_version: "0.9.2" }), true);
  assert.equal(shouldOpenIssue({ kind: "sync_folder_missing", app_version: "1.2.3-beta.1" }), true);
  assert.equal(shouldOpenIssue({ kind: "spam123", app_version: "0.9.2" }), false);
  assert.equal(shouldOpenIssue({ kind: "crash", app_version: "unknown" }), false);
  assert.equal(shouldOpenIssue({ kind: "crash", app_version: "9.9.9.9.9" }), false);
});

test("summaryCode is a single inline code span", () => {
  const s = summaryCode("a `b`\n\n# c\r\n ``` d #123 @x");
  assert.ok(s.startsWith("`") && s.endsWith("`"));
  assert.equal(s.slice(1, -1).includes("`"), false);
  assert.equal(/[\r\n]/.test(s), false);
  assert.equal(summaryCode("``` "), "`(no summary)`");
});

test("IPv6 groups by /64, IPv4 untouched", () => {
  assert.equal(ipGroup("203.0.113.9"), "203.0.113.9");
  assert.equal(ipGroup("::ffff:203.0.113.9"), "203.0.113.9");
  assert.equal(ipGroup("2001:db8:1:2:aaaa:bbbb:cccc:dddd"), ipGroup("2001:DB8:1:2::1"));
  assert.notEqual(ipGroup("2001:db8:1:2::1"), ipGroup("2001:db8:1:3::1"));
  assert.equal(ipGroup("::1"), "0000:0000:0000:0000::/64");
});

test("body limit falls back to a default", () => {
  assert.equal(maxBodyBytes(undefined), 262144);
  assert.equal(maxBodyBytes("abc"), 262144);
  assert.equal(maxBodyBytes("1000"), 1000);
});

test("length limits count code points like the client", () => {
  const emoji = "\u{1F600}";
  assert.equal(parseBundle(enc({ ...good, summary: emoji.repeat(500) })).error, undefined);
  assert.equal(parseBundle(enc({ ...good, summary: emoji.repeat(501) })).error.error, "invalid_summary");
  assert.equal(parseBundle(enc({ ...good, note: emoji.repeat(2000) })).error, undefined);
  assert.equal(parseBundle(enc({ ...good, log_tail: [emoji.repeat(300)] })).error, undefined);
  assert.equal(parseBundle(enc({ ...good, blob: emoji.repeat(20000) })).error, undefined);
});

test("A77a bundle with extras is accepted; oversized extras are rejected", () => {
  const full = {
    ...good,
    kind: "sync_folder_missing",
    log_tail: Array.from({ length: 200 }, (_, i) => `line ${i}`),
    state: {
      db_schema_version: 12,
      row_counts: { event_log: 10, owned_games: 3, sessions: 5 },
      sync_transports: ["folder", "lan"],
      key_fingerprint: "0123456789abcdef",
      event_log_heads: {},
      needs_repair: false,
      failing_migration_step: null,
    },
    sync_trace: ["a", "b"],
    note: "it broke after I moved the folder",
  };
  assert.equal(parseBundle(enc(full)).error, undefined);
  assert.equal(parseBundle(enc({ ...full, log_tail: Array(201).fill("x") })).error.error, "invalid_log_tail");
  assert.equal(parseBundle(enc({ ...full, log_tail: ["x".repeat(301)] })).error.error, "invalid_log_tail");
  assert.equal(parseBundle(enc({ ...full, sync_trace: Array(61).fill("x") })).error.error, "invalid_sync_trace");
  assert.equal(parseBundle(enc({ ...full, note: "x".repeat(2001) })).error.error, "invalid_note");
  assert.equal(parseBundle(enc({ ...full, state: "no" })).error.error, "invalid_state");
});
