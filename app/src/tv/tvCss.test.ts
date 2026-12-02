import { describe, expect, it } from "vitest";

type Fs = { readFileSync: (path: string, encoding: string) => string };
// @ts-expect-error the project has no node types; vitest runs in node
const { readFileSync } = (await import("node:fs")) as Fs;
const dir = `${(import.meta as unknown as { dirname: string }).dirname}/../styles`;
const css = (name: string) => readFileSync(`${dir}/${name}`, "utf8");
const rules = (text: string) => Array.from(text.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g), (m) => ({ selector: m[1]!.trim(), body: m[2]! }));

describe("TV styles", () => {
  it("sets every font size on the game card at 24 TV pixels or more", () => {
    for (const r of rules(css("tv-card.css"))) {
      for (const m of r.body.matchAll(/font-size:\s*([^;]+);/g)) {
        const v = m[1]!.trim();
        const n = /^calc\((\d+(?:\.\d+)?) \* var\(--tv-u\)\)$/.exec(v);
        expect(n ? Number(n[1]) >= 24 : v === "var(--tv-body)", `${r.selector} { font-size: ${v} }`).toBe(true);
      }
    }
  });

  it("draws TV buttons at radius 18 and at least 64 high, the primary at 76, the card's actions at 80", () => {
    const tv = rules(css("tv.css"));
    expect(tv.find((r) => r.selector === '[data-tv="1"] .btn')?.body).toContain("border-radius: calc(18 * var(--tv-u))");
    expect(tv.find((r) => r.selector === '[data-tv="1"] .btn.btn-primary')?.body).toContain("min-height: calc(76 * var(--tv-u))");
    expect(css("tv.css")).toMatch(/--tv-target: calc\(64px/);
    expect(rules(css("tv-card.css")).find((r) => r.selector === '[data-tv="1"] .tvcard-main .cd-actions .btn')?.body).toContain("min-height: calc(80 * var(--tv-u))");
  });

  it("marks a selection with the neutral tokens and never amber, while the focus ring is its own rule on top", () => {
    for (const file of ["tv.css", "tv-card.css", "tv-pickers.css", "tv-settings.css", "tv-library.css"]) {
      for (const r of rules(css(file))) {
        if (!/aria-(checked|pressed|selected|current)="(true|page)"|\[data-on/.test(r.selector)) continue;
        expect(r.body, `${file}: ${r.selector}`).not.toMatch(/amber|ffb347|ffd08c|255,\s*179/i);
      }
    }
    const focus = rules(css("tv.css")).find((r) => r.selector.includes(":focus") && r.body.includes("--tv-ring"));
    expect(focus?.body).toContain("0 0 0 calc(7 * var(--tv-u)) var(--tv-ring)");
  });
});
