import { render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { NO_FILTERS, visibleTiles } from "./filtering";
import { Library } from "./Library";

const COPIES = 250;

async function bigApi(): Promise<MothApi> {
  const base = fixtureApi();
  const view = await base.getLibraryView();
  const tiles = Array.from({ length: COPIES }, (_, n) => view.tiles.map((t) => ({ ...t, appid: `${t.appid}-${n}`, name: `${t.name} ${n}`, search_text: `${t.search_text} ${n}` }))).flat();
  return { ...base, getLibraryView: () => Promise.resolve({ ...view, tiles }) };
}

beforeEach(() => localStorage.clear());

describe("Library at scale", () => {
  it("filters and sorts thousands of tiles in a blink", async () => {
    const view = await (await bigApi()).getLibraryView();
    expect(view.tiles.length).toBeGreaterThanOrEqual(2000);
    const t0 = performance.now();
    for (let i = 0; i < 20; i++) visibleTiles(view.tiles, { ...NO_FILTERS, query: "a" }, "a_to_z");
    expect((performance.now() - t0) / 20).toBeLessThan(50);
  });

  it("first render of thousands of tiles stays within budget", async () => {
    localStorage.setItem("moth.library.prefs", JSON.stringify({ collapsed: [] }));
    const api = await bigApi();
    const t0 = performance.now();
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <Library />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await vi.waitFor(() => expect(document.querySelectorAll(".lb-tile").length).toBeGreaterThan(100), { timeout: 20000 });
    const ms = performance.now() - t0;
    expect(ms).toBeLessThan(15000);
  }, 30000);
});
