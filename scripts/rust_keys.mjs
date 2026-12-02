#!/usr/bin/env node
// Collects every English catalogue key the Rust code looks up through tr/tr_with/tr_plural (and wrappers),
// minus keys already in catalogues/views/de.json and catalogues/ui/de.json. Writes moth-core/src/i18n/rust_keys.json.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DEBUG = process.argv.includes("--debug");
const SRC_DIRS = ["moth-core/src", "src-tauri/src"];
const OUT = path.join(root, "moth-core/src/i18n/rust_keys.json");
const REF = ["moth-core/src/i18n/catalogues/views/de.json", "moth-core/src/i18n/catalogues/ui/de.json"];

function walk(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, out);
    else if (e.name.endsWith(".rs") && !/test/i.test(e.name)) out.push(p);
  }
  return out;
}

function tokenize(src) {
  const toks = [];
  let i = 0, line = 1;
  const n = src.length;
  const isId = (c) => /[A-Za-z0-9_]/.test(c);
  while (i < n) {
    const c = src[i];
    if (c === "\n") { line++; i++; continue; }
    if (/\s/.test(c)) { i++; continue; }
    if (c === "/" && src[i + 1] === "/") { while (i < n && src[i] !== "\n") i++; continue; }
    if (c === "/" && src[i + 1] === "*") {
      let d = 1; i += 2;
      while (i < n && d) {
        if (src[i] === "/" && src[i + 1] === "*") { d++; i += 2; }
        else if (src[i] === "*" && src[i + 1] === "/") { d--; i += 2; }
        else { if (src[i] === "\n") line++; i++; }
      }
      continue;
    }
    // raw strings r"..", r#".."#, br"..."
    let m = /^(b?)r(#*)"/.exec(src.slice(i, i + 12));
    if (m && (i === 0 || !isId(src[i - 1]))) {
      const close = '"' + m[2];
      const start = i + m[0].length;
      const end = src.indexOf(close, start);
      const v = src.slice(start, end);
      toks.push({ t: m[1] ? "bstr" : "str", v, line });
      for (const ch of src.slice(i, end + close.length)) if (ch === "\n") line++;
      i = end + close.length;
      continue;
    }
    if (c === '"' || (c === "b" && src[i + 1] === '"' && (i === 0 || !isId(src[i - 1])))) {
      const bytes = c === "b";
      if (bytes) i++;
      i++;
      let v = "";
      const startLine = line;
      while (i < n && src[i] !== '"') {
        if (src[i] === "\\") {
          const e = src[i + 1];
          i += 2;
          if (e === "n") v += "\n";
          else if (e === "t") v += "\t";
          else if (e === "r") v += "\r";
          else if (e === "0") v += "\0";
          else if (e === "\\") v += "\\";
          else if (e === '"') v += '"';
          else if (e === "'") v += "'";
          else if (e === "x") { v += String.fromCharCode(parseInt(src.slice(i, i + 2), 16)); i += 2; }
          else if (e === "u") {
            const end = src.indexOf("}", i);
            v += String.fromCodePoint(parseInt(src.slice(i + 1, end).replace(/_/g, ""), 16));
            i = end + 1;
          } else if (e === "\n" || e === "\r") {
            if (e === "\n") line++;
            while (i < n && /\s/.test(src[i])) { if (src[i] === "\n") line++; i++; }
          } else v += e;
        } else { if (src[i] === "\n") line++; v += src[i++]; }
      }
      i++;
      toks.push({ t: bytes ? "bstr" : "str", v, line: startLine });
      continue;
    }
    if (c === "'") {
      if (src[i + 1] === "\\") { i += 2; while (src[i] !== "'") i++; i++; toks.push({ t: "chr", v: "", line }); continue; }
      if (src[i + 2] === "'") { toks.push({ t: "chr", v: src[i + 1], line }); i += 3; continue; }
      i++; // lifetime tick
      continue;
    }
    if (/[A-Za-z_]/.test(c)) {
      let j = i;
      while (j < n && isId(src[j])) j++;
      toks.push({ t: "id", v: src.slice(i, j), line });
      i = j;
      continue;
    }
    if (/[0-9]/.test(c)) {
      let j = i;
      while (j < n && /[0-9A-Za-z_.]/.test(src[j]) && !(src[j] === "." && !/[0-9]/.test(src[j + 1] || ""))) j++;
      toks.push({ t: "num", v: src.slice(i, j), line });
      i = j;
      continue;
    }
    toks.push({ t: "p", v: c, line });
    i++;
  }
  return toks;
}

const OPEN = { "(": ")", "[": "]", "{": "}" };
const isP = (t, v) => t && t.t === "p" && t.v === v;
const isId = (t, v) => t && t.t === "id" && (v === undefined || t.v === v);

function matchClose(toks, i) {
  let d = 0;
  for (let j = i; j < toks.length; j++) {
    const t = toks[j];
    if (t.t !== "p") continue;
    if (OPEN[t.v]) d++;
    else if (t.v === ")" || t.v === "]" || t.v === "}") { d--; if (d === 0) return j; }
  }
  return toks.length - 1;
}

function stripTests(toks) {
  const out = [];
  for (let i = 0; i < toks.length; i++) {
    if (isP(toks[i], "#") && (isP(toks[i + 1], "[") || (isP(toks[i + 1], "!") && isP(toks[i + 2], "[")))) {
      const open = isP(toks[i + 1], "[") ? i + 1 : i + 2;
      const close = matchClose(toks, open);
      const inner = toks.slice(open + 1, close).map((t) => t.v).join("");
      if (inner === "cfg(test)") {
        let j = close + 1;
        while (isP(toks[j], "#") && isP(toks[j + 1], "[")) j = matchClose(toks, j + 1) + 1;
        let d = 0;
        for (; j < toks.length; j++) {
          const t = toks[j];
          if (t.t !== "p") continue;
          if (t.v === "(" || t.v === "[") d++;
          else if (t.v === ")" || t.v === "]") d--;
          else if (d === 0 && t.v === ";") break;
          else if (d === 0 && t.v === "{") { j = matchClose(toks, j); break; }
        }
        i = j;
        continue;
      }
    }
    out.push(toks[i]);
  }
  return out;
}

function splitTop(toks, from, to) {
  const parts = [];
  let cur = [], d = 0, ang = 0;
  for (let i = from; i < to; i++) {
    const t = toks[i];
    if (t.t === "p") {
      if (OPEN[t.v]) d++;
      else if (t.v === ")" || t.v === "]" || t.v === "}") d--;
      else if (d === 0 && t.v === "<") ang++;
      else if (d === 0 && t.v === ">" && !isP(toks[i - 1], "-") && !isP(toks[i - 1], "=") && ang > 0) ang--;
      else if (d === 0 && ang === 0 && t.v === ",") { parts.push(cur); cur = []; continue; }
    }
    cur.push(t);
  }
  if (cur.length) parts.push(cur);
  return parts;
}

const files = SRC_DIRS.flatMap((d) => walk(path.join(root, d)));
const parsed = files.map((f) => ({ file: path.relative(root, f), toks: stripTests(tokenize(fs.readFileSync(f, "utf8"))) }));

// ---- index: consts/statics, fns returning str, params
const consts = new Map(); // name -> [{strs:[{v,line,file}] , file}]
const fnsByName = new Map(); // name -> [{file, params:[names], retStr, bodyFrom, bodyTo, toks}]
const strsIn = (toks, from, to, file) => {
  const r = [];
  for (let i = from; i < to; i++) if (toks[i].t === "str") r.push({ v: toks[i].v, line: toks[i].line, file });
  return r;
};
function paramNames(toks, from, to) {
  const names = [];
  for (const p of splitTop(toks, from, to)) {
    let k = 0;
    while (k < p.length && (isP(p[k], "&") || isId(p[k], "mut") || isId(p[k], "ref"))) k++;
    if (!p[k]) continue;
    if (isId(p[k], "self")) continue;
    if (p.some((t) => isId(t, "self")) && !p.some((t) => isP(t, ":"))) continue;
    const colon = p.findIndex((t) => isP(t, ":"));
    const strLike = colon < 0 || p.slice(colon).some((t) => isId(t, "str") || isId(t, "String") || isId(t, "Into"));
    names.push(p[k].t === "id" && strLike ? p[k].v : null);
  }
  return names;
}
for (const { file, toks } of parsed) {
  for (let i = 0; i < toks.length; i++) {
    const t = toks[i];
    if (isId(t, "const") || isId(t, "static")) {
      let j = i + 1;
      if (isId(toks[j], "mut")) j++;
      if (toks[j] && toks[j].t === "id" && isP(toks[j + 1], ":")) {
        const name = toks[j].v;
        let d = 0, k = j;
        let eq = -1;
        for (; k < toks.length; k++) {
          const x = toks[k];
          if (x.t === "p") {
            if (OPEN[x.v]) d++;
            else if (x.v === ")" || x.v === "]" || x.v === "}") d--;
            else if (d === 0 && x.v === "=" && eq < 0) eq = k;
            else if (d === 0 && x.v === ";") break;
          }
        }
        if (eq > 0) {
          const arr = consts.get(name) || [];
          arr.push({ strs: strsIn(toks, eq, k, file), from: eq, to: k, toks, file });
          consts.set(name, arr);
        }
        i = k;
      }
    }
    if (isId(t, "fn") && toks[i + 1] && toks[i + 1].t === "id") {
      const name = toks[i + 1].v;
      let j = i + 2;
      if (isP(toks[j], "<")) { let d = 0; for (; j < toks.length; j++) { if (isP(toks[j], "<")) d++; else if (isP(toks[j], ">") && !isP(toks[j - 1], "-")) { d--; if (!d) { j++; break; } } } }
      if (!isP(toks[j], "(")) continue;
      const pc = matchClose(toks, j);
      const params = paramNames(toks, j + 1, pc);
      let k = pc + 1, ret = [];
      if (isP(toks[k], "-") && isP(toks[k + 1], ">")) {
        k += 2;
        while (k < toks.length && !isP(toks[k], "{") && !isP(toks[k], ";") && !isId(toks[k], "where")) { ret.push(toks[k]); k++; }
      }
      while (k < toks.length && !isP(toks[k], "{") && !isP(toks[k], ";")) k++;
      if (isP(toks[k], "{")) {
        const bc = matchClose(toks, k);
        const rec = { file, params, retStr: ret.some((x) => isId(x, "str")) || (ret.some((x) => isId(x, "String")) && false), bodyFrom: k, bodyTo: bc, toks, name };
        const arr = fnsByName.get(name) || [];
        arr.push(rec);
        fnsByName.set(name, arr);
      }
    }
  }
}

// ---- sinks
// kind single: {idx}; plural: {n, one, other}
const sinks = new Map();
const closureSinks = new Set();
const addSink = (name, s) => { const a = sinks.get(name) || []; if (!a.some((x) => JSON.stringify(x) === JSON.stringify(s))) { a.push(s); sinks.set(name, a); return true; } return false; };
addSink("tr", { k: "single", idx: 1 });
addSink("i18n_key", { k: "single", idx: 0 });
addSink("tr_with", { k: "single", idx: 1 });
addSink("tr_plural", { k: "plural", one: 2, other: 3 });
addSink("tr_plural_with", { k: "plural", one: 2, other: 3 });
addSink("tr_plural_grouped_with", { k: "plural", one: 2, other: 3 });
addSink("plural_template", { k: "plural", one: 2, other: 3 });
addSink("plural", { k: "plural", one: 2, other: 3 });
addSink("plural_grouped", { k: "plural", one: 2, other: 3 });

const found = new Map(); // key -> {key, plural_of, placeholders, where}
const unresolved = [];
const notes = [];
const ph = (s) => (s.match(/\{\}/g) || []).length;
function add(key, where, extra = {}) {
  if (!found.has(key)) found.set(key, { key, ...extra, placeholders: ph(extra.plural_of ? extra.plural_of.replace(/\|other$/, "") : key.replace(/\|(one|other)$/, "")), where });
}
function addPlural(one, other, where) {
  add(other + "|other", where);
  if (one !== other) add(one, where, { plural_of: other + "|other" });
}

function litOf(arg) {
  // all-literal (concat! allowed) arg -> string, else null
  let a = arg.filter((t) => !(isP(t, "&")));
  if (a.length === 4 && isId(a[0], "Some") && isP(a[1], "(") && isP(a[3], ")")) a = [a[2]];
  if (a.length === 1 && a[0].t === "str") return a[0].v;
  if (a.length >= 3 && isId(a[0], "concat") && isP(a[1], "!")) {
    const inner = a.slice(2);
    if (inner.every((t) => t.t === "str" || isP(t, "(") || isP(t, ")") || isP(t, ","))) return inner.filter((t) => t.t === "str").map((t) => t.v).join("");
  }
  return null;
}

// resolve a non-literal expression into candidate literals; returns {strs, how} or null
function resolveExpr(arg, ctx) {
  const strs = [];
  const direct = arg.filter((t) => t.t === "str");
  const hasCall = arg.some((t, i) => t.t === "id" && isP(arg[i + 1], "(") );
  // identifiers naming consts
  let ok = false;
  for (let i = 0; i < arg.length; i++) {
    const t = arg[i];
    if (t.t === "id" && consts.has(t.v) && !isP(arg[i + 1], "(")) {
      for (const c of consts.get(t.v)) strs.push(...c.strs);
      ok = true;
    }
    if (t.t === "id" && isP(arg[i + 1], "(") && fnsByName.has(t.v) && t.v !== "tr") {
      for (const f of fnsByName.get(t.v)) {
        if (!f.retStr) continue;
        strs.push(...strsIn(f.toks, f.bodyFrom, f.bodyTo, f.file));
        ok = true;
      }
    }
  }
  if (direct.length) {
    // strings inside if/else/match arms of the expression (not inside nested calls to other things like format!)
    for (const t of direct) strs.push({ v: t.v, line: t.line, file: ctx.file });
    ok = true;
  }
  return ok ? strs : null;
}


// ---- local-binding resolution (let x = "..", closure/for tuple patterns over literal arrays or consts)
function tupleStrs(toks, from, to, path, file, depth = 0) {
  const out = [];
  const seg = toks.slice(from, to);
  const walkArr = (arr, path) => {
    for (let i = 0; i < arr.length; i++) {
      const t = arr[i];
      if (t.t === "id" && consts.has(t.v) && !isP(arr[i + 1], "(") && depth < 3) {
        for (const c of consts.get(t.v)) out.push(...tupleStrs(c.toks, c.from, c.to, path, c.file, depth + 1));
      }
      if (t.t === "id" && !consts.has(t.v) && isP(arr[i + 1], undefined) === false && depth < 3 && arr === seg && !isP(arr[i + 1], "(") && !isP(arr[i + 1], ".") && !isP(arr[i - 1], ".") && !isP(arr[i - 1], ":")) {
        for (let j = from - 1; j >= 0; j--) {
          if (isId(toks[j], "let") && isId(toks[j + 1], t.v) && isP(toks[j + 2], "=")) {
            let d = 0, e = j + 3;
            for (; e < toks.length; e++) { const x = toks[e]; if (x.t === "p") { if (OPEN[x.v]) d++; else if (x.v === ")" || x.v === "]" || x.v === "}") d--; else if (d === 0 && x.v === ";") break; } }
            out.push(...tupleStrs(toks, j + 3, e, path, file, depth + 1));
            break;
          }
        }
      }
      if (isP(t, "[")) {
        const c = matchClose(arr, i);
        for (const child of splitTop(arr, i + 1, c)) pick(child, path);
        i = c;
      }
    }
  };
  const pick = (child, path) => {
    if (!path.length) {
      const lit = litOf(child);
      if (lit !== null) out.push({ v: lit, line: child[0].line, file });
      return;
    }
    if (isP(child[0], "(") || (isP(child[0], "&") && isP(child[1], "("))) {
      const o = isP(child[0], "(") ? 0 : 1;
      const c = matchClose(child, o);
      const parts = splitTop(child, o + 1, c);
      if (parts[path[0]]) pick(parts[path[0]], path.slice(1));
    }
  };
  walkArr(seg, path);
  return out;
}
function patPath(pat, name) {
  // pat: tokens; returns index path of name or null
  const a = pat.filter((t) => !isP(t, "&") && !isId(t, "mut") && !isId(t, "ref"));
  if (a.length === 1 && a[0].t === "id") return a[0].v === name ? [] : null;
  if (isP(a[0], "(")) {
    const parts = splitTop(a, 1, matchClose(a, 0));
    for (let i = 0; i < parts.length; i++) { const r = patPath(parts[i], name); if (r) return [i, ...r]; }
  }
  return null;
}
function stmtStart(toks, at, lo) {
  let d = 0;
  for (let i = at - 1; i >= lo; i--) {
    const t = toks[i];
    if (t.t !== "p") continue;
    if (t.v === ")" || t.v === "]" || t.v === "}") d++;
    else if (t.v === "(" || t.v === "[") { if (d > 0) d--; }
    else if (t.v === "{") { if (d === 0) return i + 1; d--; }
    else if (d === 0 && (t.v === ";" || t.v === "=")) return i + 1;
  }
  return lo;
}
function resolveLocal(toks, i, name, scopeLo, file) {
  const out = [];
  // let name = ...;
  for (let j = i - 1; j >= scopeLo; j--) {
    if (isId(toks[j], "let")) {
      let k = j + 1;
      if (isId(toks[k], "mut")) k++;
      if (isId(toks[k], name) && (isP(toks[k + 1], "=") || isP(toks[k + 1], ":"))) {
        let eq = k; while (!isP(toks[eq], "=")) eq++;
        let d = 0, e = eq + 1;
        for (; e < toks.length; e++) { const x = toks[e]; if (x.t === "p") { if (OPEN[x.v]) d++; else if (x.v === ")" || x.v === "]" || x.v === "}") d--; else if (d === 0 && x.v === ";") break; } }
        const expr = toks.slice(eq + 1, e);
        const lit = litOf(expr);
        if (lit !== null) return [{ v: lit, line: toks[eq].line, file }];
        const r = resolveExpr(expr, { file });
        if (r) return r;
      }
    }
  }
  // let (a, b, c) = expr;
  for (let j = i - 1; j >= scopeLo; j--) {
    if (isId(toks[j], "let") && isP(toks[j + 1], "(")) {
      const pc = matchClose(toks, j + 1);
      const path = patPath(toks.slice(j + 1, pc + 1), name);
      let eqAt = pc + 1;
      if (isP(toks[eqAt], ":")) { let dd = 0; for (; eqAt < toks.length; eqAt++) { const x = toks[eqAt]; if (x.t === "p") { if (OPEN[x.v]) dd++; else if (x.v === ")" || x.v === "]" || x.v === "}") dd--; else if (dd === 0 && x.v === "=") break; } } }
      if (path && isP(toks[eqAt], "=")) {
        let d = 0, e = eqAt + 1;
        for (; e < toks.length; e++) { const x = toks[e]; if (x.t === "p") { if (OPEN[x.v]) d++; else if (x.v === ")" || x.v === "]" || x.v === "}") d--; else if (d === 0 && x.v === ";") break; } }
        const res = tupleStrs(toks, eqAt + 1, e, path, file);
        const scanTuples = (tk, from, to, fl) => {
          for (let q = from; q < to; q++) {
            if (isP(tk[q], "(") && (isP(tk[q - 1], ">") || isP(tk[q - 1], "{") || isP(tk[q - 1], "="))) {
              const c = matchClose(tk, q);
              const parts = splitTop(tk, q + 1, c);
              const lit = parts[path[0]] && path.length === 1 ? litOf(parts[path[0]]) : null;
              if (lit !== null) res.push({ v: lit, line: tk[q].line, file: fl });
            }
          }
        };
        scanTuples(toks, eqAt + 1, e, file);
        for (let q = eqAt + 1; q < e; q++) {
          if (toks[q].t === "id" && isP(toks[q + 1], "(") && fnsByName.has(toks[q].v)) for (const f of fnsByName.get(toks[q].v)) if (f.name !== "tr") scanTuples(f.toks, f.bodyFrom, f.bodyTo, f.file);
        }
        if (res.length) return res;
      }
    }
  }
  // closure param bound to a fn parameter via Option::map: param.map(|x| ..)
  for (let j = i - 1; j >= scopeLo; j--) {
    if (isP(toks[j], "|") && isId(toks[j + 1], name) && isP(toks[j + 2], "|") && isP(toks[j - 1], "(") && toks[j - 2] && /^(map|and_then|map_or_else|filter_map)$/.test(toks[j - 2].v) && isP(toks[j - 3], ".") && toks[j - 4].t === "id") {
      const inner = resolveLocal(toks, j - 4, toks[j - 4].v, scopeLo, file);
      if (inner && !inner.viaParam) return inner;
      return { viaParam: toks[j - 4].v };
    }
  }
  // x.and_then(path::to_fn).map(|name| ..) where the fn returns literals
  for (let j = i - 1; j >= scopeLo; j--) {
    if (isP(toks[j], "|") && isId(toks[j + 1], name) && isP(toks[j + 2], "|") && isP(toks[j - 1], "(") && isP(toks[j - 2], "") === false && toks[j - 2] && /^(map|and_then)$/.test(toks[j - 2].v)) {
      const st = stmtStart(toks, j, scopeLo);
      const r = [];
      for (let q = st; q < j; q++) if (toks[q].t === "id" && fnsByName.has(toks[q].v) && toks[q].v !== "tr" && !isP(toks[q + 1], "(")) for (const f of fnsByName.get(toks[q].v)) if (f.retStr) r.push(...strsIn(f.toks, f.bodyFrom, f.bodyTo, f.file));
      if (r.length) return r;
    }
  }
  // closure pattern |pat| or for pat in
  for (let j = i - 1; j >= scopeLo; j--) {
    if (isP(toks[j], "|") && !isP(toks[j - 1], "|") && !isP(toks[j + 1], "|")) {
      let e = j + 1; while (e < i && !isP(toks[e], "|")) e++;
      if (!isP(toks[e], "|")) continue;
      const params = splitTop(toks, j + 1, e);
      for (const pr of params) {
        const colon = pr.findIndex((t) => isP(t, ":"));
        const pat = colon < 0 ? pr : pr.slice(0, colon);
        const path = patPath(pat, name);
        if (path) {
          const st = stmtStart(toks, j, scopeLo);
          const found = tupleStrs(toks, st, j, path, file);
          if (found.length) return found;
          if (isId(toks[st]) && isP(toks[st + 1], ".") && isId(toks[st + 2], "iter")) return { tupleParam: toks[st].v, path };
        }
      }
    }
    if (isId(toks[j], "for")) {
      let e = j + 1; while (e < i && !isId(toks[e], "in")) e++;
      if (isId(toks[e], "in")) {
        const path = patPath(toks.slice(j + 1, e), name);
        if (path) {
          let b = e + 1; while (b < toks.length && !isP(toks[b], "{")) b++;
          const found = tupleStrs(toks, e + 1, b, path, file);
          if (found.length) return found;
        }
      }
    }
  }
  return null;
}

const paramPass = []; // wrapper discoveries pending
function scan(round) {
  let changed = false;
  for (const { file, toks } of parsed) {
    // enclosing fn / closure params
    const scopes = [];
    for (const [name, arr] of fnsByName) for (const f of arr) if (f.file === file) scopes.push({ ...f, kind: "fn" });
    // closures: let NAME = |a, b| ...
    for (let i = 0; i + 3 < toks.length; i++) {
      if (isId(toks[i], "let") && (toks[i + 1].t === "id" || isId(toks[i + 1], "mut"))) {
        let j = i + 1;
        if (isId(toks[j], "mut")) j++;
        const name = toks[j].v;
        if (isP(toks[j + 1], "=") && (isP(toks[j + 2], "|") || isId(toks[j + 2], "move") && isP(toks[j + 3], "|"))) {
          let a = j + 2;
          if (isId(toks[a], "move")) a++;
          let e = a + 1;
          while (!isP(toks[e], "|")) e++;
          const params = paramNames(toks, a + 1, e);
          // body: to end of statement
          let d = 0, k = e + 1;
          for (; k < toks.length; k++) {
            const x = toks[k];
            if (x.t === "p") {
              if (OPEN[x.v]) d++;
              else if (x.v === ")" || x.v === "]" || x.v === "}") d--;
              else if (d === 0 && x.v === ";") break;
            }
            if (d < 0) break;
          }
          scopes.push({ file, params, bodyFrom: e + 1, bodyTo: k, toks, name, kind: "closure" });
        }
      }
    }
    const scopeAt = (i) => {
      let best = null;
      for (const s of scopes) if (i >= s.bodyFrom && i <= s.bodyTo && (!best || s.bodyFrom >= best.bodyFrom)) best = s;
      return best;
    };
    for (let i = 0; i < toks.length - 1; i++) {
      const t = toks[i];
      if (t.t !== "id" || !isP(toks[i + 1], "(") || !sinks.has(t.v)) continue;
      if (isId(toks[i - 1], "fn") || file.endsWith("i18n/mod.rs")) continue;
      const close = matchClose(toks, i + 1);
      const args = splitTop(toks, i + 2, close);
      const where = `${file}:${t.line}`;
      for (const s of sinks.get(t.v)) {
        if (s.file && s.file !== file) continue;
        const builtin = ["tr", "tr_with", "tr_plural", "plural", "plural_grouped"].includes(t.v);
        const handle = (arg, role) => {
          if (!arg) return null;
          const lit = litOf(arg);
          if (lit !== null) return { lits: [lit] };
          const bare = arg.filter((x) => !isP(x, "&"));
          if (bare.length === 1 && bare[0].t === "id") {
            const sc = scopeAt(i);
            if (sc && sc.params.includes(bare[0].v)) {
              return { param: { sc, idx: sc.params.indexOf(bare[0].v) } };
            }
          }
          const r = resolveExpr(arg, { file });
          if (r) return { lits: r.map((x) => x.v), approx: true, strs: r };
          if (bare.length === 1 && bare[0].t === "id") {
            const sc = scopeAt(i);
            const top = scopes.filter((x) => x.kind === "fn" && i >= x.bodyFrom && i <= x.bodyTo).sort((a, b) => a.bodyFrom - b.bodyFrom)[0];
            const rl = resolveLocal(toks, i, bare[0].v, top ? top.bodyFrom : 0, file);
            if (rl && rl.tupleParam) {
              if (top && top.params.includes(rl.tupleParam)) return { param: { sc: top, idx: top.params.indexOf(rl.tupleParam), path: rl.path } };
            } else if (rl && rl.viaParam) {
              if (top && top.params.includes(rl.viaParam)) return { param: { sc: top, idx: top.params.indexOf(rl.viaParam) } };
            } else if (rl) return { lits: rl.map((x) => x.v), approx: true };
          }
          {
            const top = scopes.filter((x) => x.kind === "fn" && i >= x.bodyFrom && i <= x.bodyTo).sort((a, b) => a.bodyFrom - b.bodyFrom)[0];
            const acc = [];
            for (const x of arg) if (x.t === "id" && !/^(if|else|match)$/.test(x.v)) { const rl = resolveLocal(toks, i, x.v, top ? top.bodyFrom : 0, file); if (Array.isArray(rl)) acc.push(...rl); }
            if (acc.length) return { lits: acc.map((x) => x.v), approx: true };
          }
          return { unresolved: true };
        };
        if (s.k === "single" && s.path) {
          if (args[s.idx]) for (const x of tupleStrs(args[s.idx], 0, args[s.idx].length, s.path, file)) add(x.v, where);
          continue;
        }
        if (s.k === "single") {
          const res = handle(args[s.idx], "key");
          if (!res) continue;
          if (res.lits) for (const v of res.lits) add(v, where);
          else if (res.param) {
            const nm = res.param.sc.name;
            if (nm && addSink(nm, { k: "single", idx: res.param.idx, ...(res.param.path ? { path: res.param.path } : {}), ...(res.param.sc.kind === "closure" ? { file } : {}) })) changed = true;
          } else if (round === 0 && builtin) unresolved.push({ where, text: args[s.idx].map((x) => x.v).join(" ") });
        } else {
          const a = handle(args[s.one]), b = handle(args[s.other]);
          if (!a || !b) continue;
          if (a.lits && b.lits) {
            if (!a.approx && !b.approx) addPlural(a.lits[0], b.lits[0], where);
            else { for (const v of b.lits) add(v + "|other", where); for (const v of a.lits) add(v, where); }
          } else if (a.param && b.param && a.param.sc === b.param.sc) {
            const nm = a.param.sc.name;
            if (nm && addSink(nm, { k: "plural", one: a.param.idx, other: b.param.idx, ...(a.param.sc.kind === "closure" ? { file } : {}) })) changed = true;
          } else if (round === 0 && builtin) unresolved.push({ where, text: "plural " + [args[s.one], args[s.other]].map((x) => x.map((y) => y.v).join(" ")).join(" / ") });
        }
      }
    }
  }
  return changed;
}
// the sink arg indices for wrappers count from the first non-self param; `tr` etc. include lang at 0 (a normal param)
let round = 0;
// first discovery rounds run without recording; final run records
while (scan(round + 1)) { if (++round > 8) break; }
found.clear(); unresolved.length = 0;
scan(0);

// ---- supplements for flows the scan cannot follow (a struct field or a const compared in a match guard)
{
  const manual = (key, where) => add(key, where);
  const bands = consts.get("BANDS") || [];
  for (const c of bands) if (c.file.endsWith("moth-core/src/achievements.rs")) for (const x of tupleStrs(c.toks, c.from, c.to, [1], c.file)) manual(x.v, "moth-core/src/game_card/achievements.rs:23");
  for (const c of consts.get("MESSAGE") || []) if (c.file.endsWith("choice_overlap.rs")) for (const x of c.strs) manual(x.v, "src-tauri/src/year_edit.rs:294");
  const tn = parsed.find((f) => f.file === "moth-core/src/tonight.rs");
  if (tn) {
    const tk = tn.toks;
    for (let q = 0; q < tk.length; q++) {
      if (isP(tk[q], "(") && tk[q + 1] && tk[q + 1].t === "str" && isP(tk[q + 2], ",")) {
        const parts = splitTop(tk, q + 1, matchClose(tk, q));
        if (parts.length === 3 && parts[1].some((t) => isId(t, "tr") || isId(t, "tr_with") || isId(t, "why") || isId(t, "format"))) manual(tk[q + 1].v, `moth-core/src/tonight.rs:${tk[q + 1].line}`);
      }
    }
  }
}
{
  const st = parsed.find((f) => f.file === "moth-core/src/rewind_view/story.rs");
  if (st) {
    const tk = st.toks;
    for (let q = 0; q < tk.length; q++) {
      if (isP(tk[q], "(") && tk[q + 1] && tk[q + 1].t === "str" && isP(tk[q + 2], ",")) {
        const parts = splitTop(tk, q + 1, matchClose(tk, q));
        if (parts.length === 4 && parts[2].length === 1 && parts[2][0].t === "str" && parts[3].length === 1 && parts[3][0].t === "str") {
          add(parts[2][0].v, `moth-core/src/rewind_view/story.rs:${parts[2][0].line}`);
          add(parts[3][0].v, `moth-core/src/rewind_view/story.rs:${parts[3][0].line}`);
        }
      }
    }
  }
}
// ---- exclusion
const covered = new Set();
for (const r of REF) for (const k of Object.keys(JSON.parse(fs.readFileSync(path.join(root, r), "utf8")))) covered.add(k);
const out = [];
for (const e of found.values()) {
  if (e.plural_of) { if (covered.has(e.key) || covered.has(e.plural_of.replace(/\|other$/, "|one"))) continue; }
  else if (covered.has(e.key)) continue;
  if (e.key === "") continue;
  out.push(e);
}
out.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
fs.writeFileSync(OUT, JSON.stringify(out, null, 1) + "\n");
console.log(`found ${found.size}, written ${out.length} to ${path.relative(root, OUT)}; unresolved ${unresolved.length}`);
if (DEBUG) for (const u of unresolved) console.log("UNRESOLVED", u.where, u.text);
