import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { ApiContext } from "../../api";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { CoverGrid } from "./TileViews";

describe("CoverGrid A to Z scrubber", () => {
  it("jumps to the first game at or after a letter, mounting it if it was not shown yet", async () => {
    const view = await fixtureApi().getLibraryView();
    const base = view.tiles[0];
    if (!base) throw new Error("fixture has no tiles");
    const names = Array.from({ length: 120 }, (_, i) => `${String.fromCharCode(65 + Math.floor(i / 5))}${i}`);
    const tiles = names.map((name, i) => ({ ...base, appid: String(9000 + i), name }));
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    render(
      <ApiContext.Provider value={fixtureApi()}><ToastProvider><ShellProvider initialScreen="library" captureKeys={false}>
        <CoverGrid tiles={tiles} selected={new Set()} onOpen={() => undefined} onToggle={() => undefined} letters />
      </ShellProvider></ToastProvider></ApiContext.Provider>,
    );
    expect(screen.getByRole("group", { name: "A to Z" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Jump to T" }));
    expect(document.querySelector('.lb-tile[data-appid="9095"]')).not.toBeNull();
    await vi.waitFor(() => expect(scroll).toHaveBeenCalled());
  });

  it("reads the tile names once per tiles list while the scrubber is dragged", async () => {
    const view = await fixtureApi().getLibraryView();
    const base = view.tiles[0];
    if (!base) throw new Error("fixture has no tiles");
    let reads = 0;
    const tiles = Array.from({ length: 60 }, (_, i) => {
      const tile = { ...base, appid: String(8000 + i) };
      Object.defineProperty(tile, "name", { get: () => (reads++, `${String.fromCharCode(65 + Math.floor(i / 3))}${i}`), enumerable: true });
      return tile;
    });
    Element.prototype.scrollIntoView = vi.fn();
    render(
      <ApiContext.Provider value={fixtureApi()}><ToastProvider><ShellProvider initialScreen="library" captureKeys={false}>
        <CoverGrid tiles={tiles} selected={new Set()} onOpen={() => undefined} onToggle={() => undefined} letters />
      </ShellProvider></ToastProvider></ApiContext.Provider>,
    );
    const group = screen.getByRole("group", { name: "A to Z" });
    const button = screen.getByRole("button", { name: "Jump to M" });
    document.elementFromPoint = () => button;
    const before = reads;
    for (let i = 0; i < 20; i++) fireEvent.pointerMove(group, { buttons: 1, clientX: 1, clientY: i });
    expect(reads - before).toBe(0);
  });

  it("has no scrubber unless asked", () => {
    render(
      <ApiContext.Provider value={fixtureApi()}><ToastProvider><ShellProvider initialScreen="library" captureKeys={false}>
        <CoverGrid tiles={[]} selected={new Set()} onOpen={() => undefined} onToggle={() => undefined} />
      </ShellProvider></ToastProvider></ApiContext.Provider>,
    );
    expect(screen.queryByRole("group", { name: "A to Z" })).toBeNull();
  });

  it("starts selecting on a touch long-press without opening, then taps toggle instead of opening", async () => {
    vi.useFakeTimers();
    const view = await fixtureApi().getLibraryView();
    const tiles = view.tiles.slice(0, 2);
    const onOpen = vi.fn();
    const onToggle = vi.fn();
    const { rerender } = render(
      <ApiContext.Provider value={fixtureApi()}><ToastProvider><ShellProvider initialScreen="library" captureKeys={false}>
        <CoverGrid tiles={tiles} selected={new Set()} onOpen={onOpen} onToggle={onToggle} />
      </ShellProvider></ToastProvider></ApiContext.Provider>,
    );
    const cover = document.querySelector<HTMLElement>(".lb-tile .m-cover");
    if (!cover) throw new Error("no cover");
    fireEvent.pointerDown(cover, { pointerType: "touch", clientX: 5, clientY: 5 });
    vi.advanceTimersByTime(500);
    fireEvent.pointerUp(cover, { pointerType: "touch" });
    fireEvent.click(cover);
    expect(onToggle).toHaveBeenCalledTimes(1);
    expect(onOpen).not.toHaveBeenCalled();
    rerender(
      <ApiContext.Provider value={fixtureApi()}><ToastProvider><ShellProvider initialScreen="library" captureKeys={false}>
        <CoverGrid tiles={tiles} selected={new Set([tiles[0]?.appid ?? ""])} onOpen={onOpen} onToggle={onToggle} />
      </ShellProvider></ToastProvider></ApiContext.Provider>,
    );
    fireEvent.click(document.querySelectorAll<HTMLElement>(".lb-tile .m-cover")[1] as HTMLElement);
    expect(onToggle).toHaveBeenCalledTimes(2);
    expect(onOpen).not.toHaveBeenCalled();
    vi.useRealTimers();
  });

  it("keeps the scrubber to one tab stop and moves between letters with the arrow keys", async () => {
    const view = await fixtureApi().getLibraryView();
    render(
      <ApiContext.Provider value={fixtureApi()}><ToastProvider><ShellProvider initialScreen="library" captureKeys={false}>
        <CoverGrid tiles={view.tiles} selected={new Set()} onOpen={() => undefined} onToggle={() => undefined} letters />
      </ShellProvider></ToastProvider></ApiContext.Provider>,
    );
    const stops = screen.getAllByRole("button").filter((b) => b.closest(".lb-letters") && b.tabIndex === 0);
    expect(stops).toHaveLength(1);
    const first = stops[0] as HTMLElement;
    first.focus();
    fireEvent.keyDown(first, { key: "ArrowDown" });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Jump to B" }));
  });
});
