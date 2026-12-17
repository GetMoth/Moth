import { describe, expect, it } from "vitest";
import { cleanBox, cleanCss, readMessage } from "./guard";

describe("what the page takes from an effect worker", () => {
  it("keeps the styles effects use and drops anything that could cover the page or load a URL", () => {
    expect(cleanCss({ left: "-24px", width: "calc(100% + 48px)", zIndex: "2", filter: "grayscale(1) brightness(1.15)", transform: "rotate(0.1200rad)", transformOrigin: "160px 220px", opacity: "1", transition: "opacity 1.4s ease-out", visibility: "hidden", dataFx: "brew-steam" })).toEqual({
      left: "-24px",
      width: "calc(100% + 48px)",
      zIndex: "2",
      filter: "grayscale(1) brightness(1.15)",
      transform: "rotate(0.1200rad)",
      transformOrigin: "160px 220px",
      opacity: "1",
      transition: "opacity 1.4s ease-out",
      visibility: "hidden",
      dataFx: "brew-steam",
    });
    expect(cleanCss({ pointerEvents: "auto", position: "fixed", inset: "0", zIndex: "99999", backgroundImage: "url(https://x.example/a)", filter: "url(#x)", width: "image-set('a.png' 1x)", left: "expression(alert(1))" })).toBeNull();
  });

  it("refuses malformed messages and boxes", () => {
    expect(readMessage({ k: "style", id: 1, sub: 0, css: { pointerEvents: "auto" } })).toBeNull();
    expect(readMessage({ k: "dropsubs", id: "1", subs: null })).toBeNull();
    expect(readMessage({ k: "nope", id: 1 })).toBeNull();
    expect(readMessage({ k: "done", id: 3 })).toEqual({ k: "done", id: 3 });
    expect(cleanBox({ x: 0, y: 0, w: 1e9, h: 10 })).toBeNull();
    expect(cleanBox({ x: -10, y: 4, w: 200, h: 300 })).toEqual({ x: -10, y: 4, w: 200, h: 300 });
  });

  it("shipped fx-frame.html never includes the dev server address", async () => {
    // @ts-expect-error the project has no node types; vitest runs in node
    const fs = (await import("node:fs")) as { readFileSync: (path: string, encoding: string) => string };
    const dir = (import.meta as unknown as { dirname: string }).dirname;
    const html = fs.readFileSync(`${dir}/../../../public/fx-frame.html`, "utf8");
    expect(html).not.toContain("127.0.0.1:1420");
    expect(html).toContain("script-src 'self' tauri://localhost http://tauri.localhost https://tauri.localhost;");
    expect(html).toContain("connect-src 'none'");
  });
});
