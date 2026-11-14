import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, describe, expect, it } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import { PadContext } from "../pad/padContext";
import { useShell } from "./context";
import { LiveContext, type LiveLoad } from "./liveState";
import { ShellProvider } from "./ShellProvider";
import { TvTopBar } from "./TvTopBar";
import { clockLabel } from "./clockLabel";
import type { InboxItem } from "./context";
import { useInboxItems } from "./context";
let tvCss = "";
beforeAll(async () => {
  // @ts-expect-error node types are not part of the app build; vitest runs this file in node
  const { readFileSync } = (await import("node:fs")) as { readFileSync: (path: string, encoding: string) => string };
  tvCss = readFileSync("src/styles/tv.css", "utf8");
});

function Items({ n }: { n: number }) {
  const items: InboxItem[] = Array.from({ length: n }, (_, i) => ({ id: `i${i}`, kind: "k", icon: "bell", title: `t${i}`, actions: [] }));
  useInboxItems("test", items);
  return null;
}
function PaletteState() {
  return <output data-testid="palette">{String(useShell().palette.open)}</output>;
}
function Where() {
  return <output data-testid="where">{useShell().screen}</output>;
}
const at = () => screen.getByTestId("where").textContent;

const live: LiveLoad = { kind: "ready", fetchedAt: 0, status: { alive: true, open_sessions: [], elsewhere: null, detection_paused_until: null, live: { appid: "1", name: "Hollow Knight: Silksong", paused: false, played_secs: 9631, started_at: "" } as never } };

function mount(screen: "tonight" | "library" | "year" | "settings", opts: { live?: boolean; inbox?: number; glyphs?: "xbox" | "playstation" } = {}) {
  return render(
    <ApiContext.Provider value={fixtureApi()}>
      <ShellProvider initialScreen={screen}>
        <PadContext.Provider value={{ connected: true, glyphs: opts.glyphs ?? "xbox", lastInput: "pad", active: true }}>
          <LiveContext.Provider value={opts.live ? live : { kind: "loading" }}>
            <Items n={opts.inbox ?? 0} />
            <Where />
            <PaletteState />
            <TvTopBar />
          </LiveContext.Provider>
        </PadContext.Provider>
      </ShellProvider>
    </ApiContext.Provider>,
  );
}

describe("TvTopBar", () => {
  it("shows the mark, the three tabs with the current one marked, Search and Settings", () => {
    mount("library");
    const nav = screen.getByRole("navigation", { name: "Main" });
    expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual(["Tonight", "Library", "Year"]);
    expect(within(nav).getByRole("button", { name: "Library" }).getAttribute("aria-current")).toBe("page");
    expect(within(nav).getByRole("button", { name: "Tonight" }).getAttribute("aria-current")).toBeNull();
    expect(screen.getByRole("button", { name: "Moth, go to Tonight" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Search and commands" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy();
  });

  it("puts LB and RB glyphs either side of the tabs in the connected glyph set", () => {
    const { container } = mount("tonight", { glyphs: "playstation" });
    const glyphs = container.querySelectorAll(".tvbar-tabs > .pad-glyph");
    expect(glyphs).toHaveLength(2);
    expect(glyphs[0]!.getAttribute("data-button")).toBe("lb");
    expect(glyphs[1]!.getAttribute("data-button")).toBe("rb");
    expect(glyphs[0]!.getAttribute("data-set")).toBe("playstation");
    expect(container.querySelector(".tvbar-tabs")!.firstElementChild).toBe(glyphs[0]);
    expect(container.querySelector(".tvbar-tabs")!.lastElementChild).toBe(glyphs[1]);
  });

  it("goes where the tabs, Settings and the mark say", () => {
    mount("tonight");
    fireEvent.click(screen.getByRole("button", { name: "Year" }));
    expect(at()).toBe("year");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(at()).toBe("settings");
    fireEvent.click(screen.getByRole("button", { name: "Moth, go to Tonight" }));
    expect(at()).toBe("tonight");
  });

  it("shows the live pill on other pages while recording, not on Tonight, and never without a session", () => {
    const { unmount } = mount("library", { live: true });
    expect(screen.getByRole("button", { name: "Live session" })).toBeTruthy();
    unmount();
    mount("tonight", { live: true });
    expect(screen.queryByRole("button", { name: "Live session" })).toBeNull();
  });

  it("counts what needs you on the bell, and shows no count when nothing does", () => {
    const { container, unmount } = mount("tonight", { inbox: 3 });
    expect(container.querySelector(".m-bell-count")!.textContent).toBe("3");
    expect(screen.getByRole("button", { name: "3 things need you" })).toBeTruthy();
    unmount();
    const empty = mount("tonight", { inbox: 0 });
    expect(empty.container.querySelector(".m-bell-count")).toBeNull();
  });

  it("opens the command list from Search", () => {
    mount("tonight");
    act(() => void fireEvent.click(screen.getByRole("button", { name: "Search and commands" })));
    expect(screen.getByTestId("palette").textContent).toBe("true");
  });

  it("formats the clock as a short weekday and 24-hour time", () => {
    expect(clockLabel(new Date(2026, 9, 17, 21, 40).getTime())).toBe("Sat 21:40");
  });
});

describe("TV stylesheet", () => {
  it("has the README focus ring with scale 1.04, 1.06 for covers, and shows only for the pad", () => {
    expect(tvCss).toContain('[data-tv="1"][data-input="pad"]');
    expect(tvCss).toContain("inset 0 0 0 1.5px var(--tv-ring-inset)");
    expect(tvCss).toContain("--tv-ring-inset: rgba(238, 234, 247, 0.35)");
    expect(tvCss).toContain("--tv-ring-gap: #100e1a");
    expect(tvCss).toContain("--tv-ring: #eeeaf7");
    expect(tvCss).toMatch(/calc\(4 \* var\(--tv-u\)\) var\(--tv-ring-gap\), 0 0 0 calc\(7 \* var\(--tv-u\)\) var\(--tv-ring\)/);
    expect(tvCss).toContain("transform: scale(1.04)");
    expect(tvCss).toContain("transform: scale(1.06)");
  });

  it("drops the scale for reduced motion and keeps the ring", () => {
    expect(tvCss).toMatch(/\[data-motion="reduce"\]\[data-tv="1"\][^{]*\{ transform: none !important/);
    expect(tvCss).toContain("@media (prefers-reduced-motion: reduce)");
  });

  it("sets 64 px targets (57 on a Deck) and 24 px text, as lengths divided by the zoom", () => {
    expect(tvCss).toContain("--tv-target: calc(64px / var(--ui-zoom, 1))");
    expect(tvCss).toContain("--tv-target: calc(57px / var(--ui-zoom, 1))");
    expect(tvCss).toContain("--tv-body: calc(24px * var(--tv-k) / var(--ui-zoom, 1))");
    expect(tvCss).toContain("html[data-deck=\"1\"] { --tv-k: 0.75; }");
    expect(tvCss).toMatch(/\.tvbar-tab[^{]*\{ min-height: var\(--tv-target\)/);
  });

  it("keeps a high-contrast ring and the 96 px safe margin", () => {
    expect(tvCss).toContain('[data-a11y="hc"] { --tv-ring: #ffffff');
    expect(tvCss).toContain("--tv-safe: calc(96px / var(--ui-zoom, 1))");
    expect(tvCss).toContain("--tv-safe: calc(48px / var(--ui-zoom, 1))");
  });

  it("never uses amber for the ring", () => {
    const ring = tvCss.slice(tvCss.indexOf("[data-tv=\"1\"][data-input=\"pad\"] :is(button"), tvCss.indexOf("/* The screen keeps"));
    expect(ring).not.toMatch(/amber|ffb347|ffd08c/i);
  });
});
