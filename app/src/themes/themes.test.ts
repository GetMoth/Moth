import { describe, expect, it } from "vitest";
import settings from "../api/fixtures/settings/settings.json";
import { DEFAULT_THEME, THEMES } from ".";
import { specFromPack } from "./packs";

type Fs = { existsSync: (path: string) => boolean; readFileSync: (path: string, encoding: string) => string };
type Path = { resolve: (...parts: string[]) => string };
// @ts-expect-error the project has no node types; vitest runs in node
const { existsSync, readFileSync } = (await import("node:fs")) as Fs;
// @ts-expect-error the project has no node types; vitest runs in node
const { resolve } = (await import("node:path")) as Path;
const cwd = (globalThis as unknown as { process: { cwd: () => string } }).process.cwd();

const packDir = resolve(cwd, "../../moth-themes/themes");
const cssOf = (id: string): string | undefined => {
  const file = id === "night" ? resolve(cwd, "src/styles/themes/night.css") : resolve(packDir, id, "theme.css");
  return existsSync(file) ? readFileSync(file, "utf8") : undefined;
};
const REFERENCE = "void";

/** Every custom property a theme sets under its own `html[data-theme=…]` rules, with its private `--<id>-` prefix made generic. */
function tokensOf(id: string): Set<string> {
  const css = (cssOf(id) ?? "").replace(/\/\*[\s\S]*?\*\//g, "");
  const out = new Set<string>();
  for (const [, selector, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (!selector!.includes(`html[data-theme="${id}"]`)) continue;
    for (const [, name] of body!.matchAll(/(--[\w-]+)\s*:/g)) out.add(name!.replace(`--${id}-`, "--THEME-"));
  }
  return out;
}

const themeRow = settings.groups.flatMap((g) => g.rows).find((r) => r.key === "theme");

describe("themes", () => {
  it("the public tree registers only Night; the paid themes arrive as packs", () => {
    expect(Object.keys(THEMES)).toEqual(["night"]);
    expect(DEFAULT_THEME.id).toBe("night");
  });

  it("Settings lists Night first", () => {
    expect(themeRow?.options?.[0]?.value).toBe("night");
  });

  /** Pack CSS and specs live in the closed theme repo, which has its own checks; here only Night is tested. */
  const packIds: string[] = [];

  it.each(["night", ...packIds])("%s has its CSS with a Settings card preview", (id) => {
    const css = cssOf(id);
    expect(css, `${id} css`).toBeDefined();
    const card = new RegExp(`\\.st-card\\[data-card="${id}"\\]\\s*\\{([^}]*)\\}`).exec(css ?? "")?.[1] ?? "";
    for (const t of ["--th-ground", "--th-panel", "--th-line", "--th-data", "--th-now"]) expect(card, `${id} card ${t}`).toContain(`${t}:`);
  });

  it.each(packIds)("%s sets every token the reference theme sets, and a high-contrast block", (id) => {
    expect(tokensOf(REFERENCE).size).toBeGreaterThan(100);
    const missing = [...tokensOf(REFERENCE)].filter((t) => !tokensOf(id).has(t));
    expect(missing).toEqual([]);
    expect(cssOf(id)).toContain(`html[data-theme="${id}"][data-style][data-a11y="hc"]`);
    const hcOf = (css: string, selector: string) => new Set([...css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter(([, sel]) => sel!.trim() === selector).flatMap(([, , body]) => [...body!.matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1]!)));
    const tokens = readFileSync(resolve(cwd, "src/styles/tokens.css"), "utf8");
    const hcMissing = [...hcOf(tokens, '[data-style="lamp"][data-a11y="hc"]')].filter((t) => !hcOf(cssOf(id) ?? "", `html[data-theme="${id}"][data-style][data-a11y="hc"]`).has(t));
    expect(hcMissing, "high-contrast tokens Night sets").toEqual([]);
    for (const role of ["--c-highlight", "--c-highlight-deep", "--c-highlight-light", "--c-highlight-rgb", "--c-highlight-ink"]) expect(tokensOf(id).has(role), role).toBe(true);
  });

  const specs = [DEFAULT_THEME, ...packIds.map((id) => specFromPack(readFileSync(resolve(packDir, id, "spec.json"), "utf8"), id)!)];

  it.each(specs)("$id gives the canvas effects colours they can draw", (spec) => {
    expect(spec).toBeTruthy();
    const rgb = /^\d{1,3},\d{1,3},\d{1,3}$/;
    expect(spec.glow).toMatch(rgb);
    expect(spec.speck).toMatch(/^#[0-9a-f]{6}$/i);
    for (const list of [spec.sparks, spec.bokeh]) {
      expect(list.length).toBeGreaterThan(0);
      for (const c of list) expect(c).toMatch(rgb);
    }
    for (const f of [0, 0.5, 1]) expect(spec.mark.colour(f)).toHaveLength(3);
    expect(spec.mark.btn).toHaveLength(3);
    const hex = /^#[0-9a-f]{6}$/i;
    const { pairs, wing, ...rest } = spec.art;
    for (const c of [...pairs.flat(), ...wing, ...Object.values(rest)]) expect(c).toMatch(hex);
    if (spec.backdrop.kind === "stars") {
      expect(spec.backdrop.colors.length).toBeGreaterThan(1);
      for (const c of spec.backdrop.colors) expect(c).toMatch(rgb);
    }
  });
});
