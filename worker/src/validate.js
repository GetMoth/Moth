const SCHEMA_VERSIONS = [1];

const TOKEN = /^[A-Za-z0-9][A-Za-z0-9_.:+-]{0,63}$/;
const MAX_STRING = 20000;
const MAX_DEPTH = 12;
const MAX_NODES = 20000;
const DEFAULT_MAX_BODY_BYTES = 262144;
const SEMVER = /^\d{1,4}\.\d{1,4}\.\d{1,4}(-[0-9A-Za-z.-]{1,20})?$/;

const ISSUE_KINDS = [
  "crash",
  "user_report",
  "sync",
  "panic",
  "unclean_exit",
  "frontend",
  "watcher",
  "unreadable_chunk",
  "sync_paused_for_repair",
  "secret_store_locked",
  "sync_folder_missing",
  "sync_folder_read_only",
  "drive_sign_in_expired",
  "lan_device_unreachable",
  "store_login_expired",
  "disk_full",
  "database_locked",
  "clock_out_of_step",
  "sync_file_unreadable",
  "store_answer_changed",
];

export const KNOWN_OS = ["linux", "windows", "android", "macos"];

const len = (s) => [...s].length;

export function maxBodyBytes(value) {
  const n = Number(value);
  return Number.isFinite(n) && n > 0 ? n : DEFAULT_MAX_BODY_BYTES;
}

export function shouldOpenIssue({ kind, app_version }) {
  return ISSUE_KINDS.includes(kind) && SEMVER.test(app_version);
}

export function ipGroup(ip) {
  if (!ip.includes(":")) return ip;
  const mapped = /^::ffff:(\d+\.\d+\.\d+\.\d+)$/i.exec(ip);
  if (mapped) return mapped[1];
  const [head, tail] = ip.split("::");
  const part = (t) => (t ? t.split(":").map((g) => (g.includes(".") ? "0:0" : g)).join(":").split(":") : []);
  const h = part(head);
  const t = tail === undefined ? [] : part(tail);
  const groups = tail === undefined ? h : [...h, ...Array(Math.max(0, 8 - h.length - t.length)).fill("0"), ...t];
  return groups.slice(0, 4).map((g) => g.toLowerCase().padStart(4, "0")).join(":") + "::/64";
}

export function checkRequest(request, maxBytes) {
  if (request.method !== "POST") return fail(405, "method_not_allowed");
  const type = (request.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
  if (type !== "application/json") return fail(415, "content_type_must_be_application_json");
  const len = Number(request.headers.get("content-length"));
  if (!Number.isFinite(len) || len <= 0) return fail(411, "content_length_required");
  if (len > maxBytes) return fail(413, "bundle_too_large");
  return null;
}

export async function readBody(request, maxBytes) {
  const reader = request.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > maxBytes) {
      await reader.cancel();
      return { error: fail(413, "bundle_too_large") };
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    bytes.set(c, off);
    off += c.byteLength;
  }
  return { bytes };
}

function looksExecutable(b) {
  const h = (i) => b[i];
  if (h(0) === 0x4d && h(1) === 0x5a) return true;
  if (h(0) === 0x7f && h(1) === 0x45 && h(2) === 0x4c && h(3) === 0x46) return true;
  if (h(0) === 0x23 && h(1) === 0x21) return true;
  if (h(0) === 0x50 && h(1) === 0x4b) return true;
  if (h(0) === 0xcf && h(1) === 0xfa && h(2) === 0xed && h(3) === 0xfe) return true;
  return false;
}

export function parseBundle(bytes) {
  if (looksExecutable(bytes)) return { error: fail(415, "executable_content_rejected") };
  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return { error: fail(400, "not_utf8") };
  }
  let json;
  try {
    json = JSON.parse(text);
  } catch {
    return { error: fail(400, "invalid_json") };
  }
  if (json === null || typeof json !== "object" || Array.isArray(json)) {
    return { error: fail(422, "bundle_must_be_object") };
  }
  const shape = checkShape(json);
  if (shape) return { error: fail(422, shape) };

  const v = json.schema_version;
  if (!Number.isInteger(v) || !SCHEMA_VERSIONS.includes(v)) {
    return { error: fail(422, "unsupported_schema_version") };
  }
  for (const key of ["kind", "app_version", "step"]) {
    if (typeof json[key] !== "string" || !TOKEN.test(json[key])) {
      return { error: fail(422, `invalid_${key}`) };
    }
  }
  const extras = checkExtras(json);
  if (extras) return { error: fail(422, extras) };
  const os = typeof json.os === "string" ? json.os : "";
  if (!TOKEN.test(os)) return { error: fail(422, "invalid_os") };
  if (typeof json.summary !== "string" || json.summary.length === 0 || len(json.summary) > 500) {
    return { error: fail(422, "invalid_summary") };
  }
  return {
    bundle: json,
    meta: {
      schema_version: v,
      kind: json.kind,
      app_version: json.app_version,
      os,
      step: json.step,
      summary: json.summary,
    },
  };
}

function lineList(value, maxLines, maxLine) {
  return Array.isArray(value) && value.length <= maxLines && value.every((l) => typeof l === "string" && len(l) <= maxLine);
}

function checkExtras(json) {
  if ("log_tail" in json && !lineList(json.log_tail, 200, 300)) return "invalid_log_tail";
  if ("sync_trace" in json && !lineList(json.sync_trace, 60, 300)) return "invalid_sync_trace";
  if ("note" in json && (typeof json.note !== "string" || len(json.note) > 2000)) return "invalid_note";
  if ("state" in json && (json.state === null || typeof json.state !== "object" || Array.isArray(json.state))) {
    return "invalid_state";
  }
  return null;
}

function checkShape(root) {
  let nodes = 0;
  const stack = [[root, 1]];
  while (stack.length) {
    const [node, depth] = stack.pop();
    if (++nodes > MAX_NODES) return "bundle_too_complex";
    if (depth > MAX_DEPTH) return "bundle_too_deep";
    if (typeof node === "string" && len(node) > MAX_STRING) return "string_too_long";
    if (node && typeof node === "object") {
      for (const child of Object.values(node)) stack.push([child, depth + 1]);
    }
  }
  return null;
}

const MAX_NAME = 200;
export const BULK_MAX_GAMES = 25;

export function searchName(text) {
  const clean = [...text].filter((c) => !/[\p{Cc}"\\]/u.test(c)).slice(0, MAX_NAME).join("");
  return clean.split(/\p{White_Space}+/u).filter(Boolean).join(" ");
}

function validateLookupItem(item) {
  if (item === null || typeof item !== "object" || Array.isArray(item)) return { error: fail(422, "body_must_be_object") };
  if (typeof item.name !== "string" || len(item.name) > MAX_NAME) return { error: fail(422, "invalid_name") };
  const search = searchName(item.name);
  if (!search) return { error: fail(422, "invalid_name") };
  if ("steam" in item && (typeof item.steam !== "string" || !/^[0-9]{1,12}$/.test(item.steam))) {
    return { error: fail(422, "invalid_steam") };
  }
  return { game: { name: item.name, search, steam: item.steam } };
}

export function parseLookup(bytes) {
  let json;
  try {
    json = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    return { error: fail(400, "invalid_json") };
  }
  return validateLookupItem(json);
}

export function parseLookupBulk(bytes) {
  let json;
  try {
    json = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    return { error: fail(400, "invalid_json") };
  }
  if (json === null || typeof json !== "object" || Array.isArray(json)) return { error: fail(422, "body_must_be_object") };
  if (!Array.isArray(json.games) || json.games.length === 0 || json.games.length > BULK_MAX_GAMES) {
    return { error: fail(422, "invalid_games") };
  }
  const games = [];
  for (const item of json.games) {
    const parsed = validateLookupItem(item);
    if (parsed.error) return parsed;
    games.push(parsed.game);
  }
  return { games };
}

export async function fingerprint({ kind, app_version, schema_version, step }) {
  const data = new TextEncoder().encode([kind, app_version, schema_version, step].join("\n"));
  const digest = await crypto.subtle.digest("SHA-256", data);
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("").slice(0, 32);
}

export function publicSummary(text) {
  const cleaned = text
    .replace(/https?:\/\/\S+/gi, "[link removed]")
    .replace(/[<>`]/g, "")
    .replace(/@/g, "@​")
    .replace(/[\p{Cc}\p{Zl}\p{Zp}\s]+/gu, " ")
    .trim();
  return [...cleaned].slice(0, 500).join("");
}

export function summaryCode(text) {
  return `\`${publicSummary(text) || "(no summary)"}\``;
}

export function fail(status, error) {
  return { status, error };
}
