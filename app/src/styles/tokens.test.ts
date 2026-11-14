import { describe, expect, it } from "vitest";

type Fs = { readFileSync: (path: string, encoding: string) => string; readdirSync: (path: string) => string[] };
// @ts-expect-error the project has no node types; vitest runs in node
const { readFileSync, readdirSync } = (await import("node:fs")) as Fs;
const dir = (import.meta as unknown as { dirname: string }).dirname;
const sheets = readdirSync(dir).filter((f) => f.endsWith(".css"));
const read = (f: string): string => readFileSync(`${dir}/${f}`, "utf8");

type Rule = { selector: string; body: string };

function rules(css: string): Rule[] {
  const flat = css.replace(/\/\*[\s\S]*?\*\//g, "");
  return [...flat.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({ selector: (m[1] ?? "").trim(), body: m[2] ?? "" }));
}

const SELECTED = /aria-(selected|pressed|checked|current)|:checked|data-(on|current|active|selected)=|data-(on|active|selected)\]/;
const AMBER = /#ffb347|#ffd08c|#ffc978|#f2a03a|rgba\(\s*255\s*,\s*179\s*,\s*71|var\(--(c-amber|color-accent|on-bg|on-ring|grad-lamp|p-amber)/i;
const NOT_SELECTION = [".lb-box:checked", ".lb-radio:checked", ".lb-select[aria-pressed", ".lb-row-select[aria-pressed", ".rwc-at-seg[data-current", ".lb-sheet .lb-check:has(input:checked)"];

describe("selected states", () => {
  it("never use amber: amber means live, the primary action and Log", () => {
    const offenders = sheets
      .filter((f) => f !== "moth-night.css")
      .flatMap((f) => rules(read(f)).filter((r) => SELECTED.test(r.selector) && AMBER.test(r.body) && !NOT_SELECTION.some((c) => r.selector.includes(c))).map((r) => `${f}: ${r.selector}`));
    expect(offenders).toEqual([]);
  });

  it("share one token set: fill .10, ring .30, text #eeeaf7, weight 600", () => {
    const tokens = read("tokens.css");
    expect(tokens).toMatch(/--sel-bg:\s*rgba\(238,\s*234,\s*247,\s*0?\.1\)/);
    expect(tokens).toMatch(/--sel-ring:\s*inset 0 0 0 1px rgba\(238,\s*234,\s*247,\s*0?\.3\)/);
    expect(tokens).toMatch(/--sel-text:\s*#eeeaf7/);
    expect(tokens).toMatch(/--sel-weight:\s*600/);
  });

  it("the segmented control, top nav, sheet tabs, chips and settings nav read the tokens", () => {
    const selectors = ["seg-opt:has(input:checked)", 'nav[aria-label="Play"] button[aria-current', ".m-tabs-nav > button[aria-current", ".m-tabs-sheet > button[aria-selected", ".cd-own[aria-expanded", ".st-chip[aria-pressed", ".st-nav-item[aria-current"];
    const all = sheets.filter((f) => f !== "moth-night.css").flatMap((f) => rules(read(f)));
    for (const s of selectors) {
      const hits = all.filter((r) => r.selector.includes(s));
      expect(hits.length, s).toBeGreaterThan(0);
      for (const r of hits) expect(r.body, `${s} { ${r.body} }`).toMatch(/var\(--sel-/);
    }
  });
});

describe("lamp buttons", () => {
  const lamp = [...rules(read("moth-lamp.css")), ...rules(read("moth-identity-v18.css"))];
  const norm = (s: string) => s.replace(/,\s+/g, ",");
  const last = (selector: string, prop: RegExp) => norm(lamp.filter((r) => r.selector === selector && prop.test(r.body)).at(-1)?.body ?? "");

  it("have a 12px radius on desktop", () => {
    expect(last('[data-style="lamp"] .btn', /border-radius/)).toMatch(/border-radius:\s*12px/);
    expect(last('[data-style="lamp"]', /--btn-radius/)).toMatch(/--btn-radius:\s*12px/);
  });

  it("paint the primary as the lamp gradient with an inset highlight, brighter on hover", () => {
    const primary = '[data-style="lamp"] .btn-primary, [data-style="lamp"] .btn-lamp';
    expect(last(primary, /background/)).toContain(norm("linear-gradient(180deg,#ffc978,#ffb347 55%,#f2a03a)"));
    expect(last(primary, /box-shadow/)).toContain(norm("inset 0 1px 0 rgba(255,250,240,.85), 0 10px 30px -10px rgba(255,179,71,.85)"));
    expect(last(`${primary.split(", ").map((s) => `${s}:hover`).join(", ")}`, /background/)).toContain(norm("linear-gradient(180deg,#ffd699,#ffc062 55%,#f5ab4c)"));
  });

  it("outline the secondary in neutral", () => {
    expect(last('[data-style="lamp"] .btn-secondary', /box-shadow/)).toContain("inset 0 0 0 1px #3a3650");
  });

  it("round to 18px on TV through the TV scale", () => {
    const tv = rules(read("tv.css")).filter((r) => r.selector.includes('[data-tv="1"] .btn') && /border-radius/.test(r.body));
    expect(tv.at(-1)?.body).toMatch(/border-radius:\s*calc\(18 \* var\(--tv-u\)\)/);
  });
});

describe("radii", () => {
  it("keep to the scale 4 / 8 / 12 / 14 / 16 / 18 / 20-26", () => {
    const tokens = read("tokens.css");
    const values = [...tokens.matchAll(/--radius-[a-z-]+:\s*(\d+)px/g)].map((m) => Number(m[1]));
    for (const v of values) expect([4, 8, 12, 14, 16, 18, 20, 21, 22, 23, 24, 25, 26]).toContain(v);
  });
});
