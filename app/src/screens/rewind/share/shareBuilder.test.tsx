import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../../api";
import { fixtureApi } from "../../../api/fixture";
import type { RewindView } from "../../../bindings/RewindView";
import { ToastProvider } from "../../../components/Toast";
import { ShellContext, type ShellApi } from "../../../shell/context";
import { RewindActionsContext } from "../actions";
import { ChapterContent } from "../ChapterContent";

let year: RewindView;
let sparse: RewindView;
const actions = { replay: vi.fn(), next: vi.fn(), support: vi.fn(), replayKey: 0 };

beforeEach(async () => {
  year = await fixtureApi().getRewindView({ kind: "year", year: 2026 });
  history.replaceState(null, "", "/?scene=rewind-sparse");
  sparse = await fixtureApi().getRewindView({ kind: "year", year: 2026 });
  history.replaceState(null, "", "/");
});

afterEach(() => vi.unstubAllGlobals());

function phone(on: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: on && query.includes("max-width"), media: query, addEventListener() {}, removeEventListener() {} }));
}

function show(view: RewindView) {
  const chapter = view.chapters.find((c) => c.body.kind === "share")!;
  return render(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellContext.Provider value={{ closeRewind: vi.fn() } as unknown as ShellApi}>
          <RewindActionsContext.Provider value={actions}>
            <ChapterContent view={view} chapter={chapter} />
          </RewindActionsContext.Provider>
        </ShellContext.Provider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

const card = () => document.querySelector(".rw-card") as HTMLElement;

describe("share builder controls", () => {
  it("offers Look, Lead with, For and Show my name, and no covers switch or confetti", () => {
    phone(false);
    show(year);
    for (const name of ["Look", "Lead with", "For"]) expect(screen.getByRole("group", { name })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Show my name" })).toBeChecked();
    expect(screen.queryByRole("switch", { name: /covers/i })).toBeNull();
    expect(screen.getByRole("button", { name: "Save image" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /copy link/i })).toBeNull();
    expect(document.querySelector("[data-fx='confetti'], .rw-confetti")).toBeNull();
  });

  it("lists only the lead options whose data exists", () => {
    phone(false);
    const { unmount } = show(year);
    const names = (g: HTMLElement) => within(g).getAllByRole("button").map((b) => b.textContent);
    expect(names(screen.getByRole("group", { name: "Lead with" }))).toEqual(["Finishes", "Hours", "Top game", "A title", "Play type"]);
    unmount();
    show(sparse);
    expect(names(screen.getByRole("group", { name: "Lead with" }))).toEqual(["Hours", "Top game", "A title"]);
  });

  it("draws the preview's words while its covers are still loading", async () => {
    phone(false);
    const drawn: string[] = [];
    const ctx = new Proxy({} as Record<string, unknown>, {
      get: (own, k: string) => {
        if (k === "measureText") return (s: string) => ({ width: s.length * 8, fontBoundingBoxAscent: 10, fontBoundingBoxDescent: 3 });
        if (k.startsWith("create")) return () => ({ addColorStop() {} });
        if (k === "fillText") return (s: string) => drawn.push(s);
        return k in own ? own[k] : () => {};
      },
    });
    const getContext = vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as unknown as null);
    vi.stubGlobal("Image", class {});
    show(year);
    await waitFor(() => expect(drawn).toContain("getmoth.app"));
    getContext.mockRestore();
  });

  it("sizes: Story, Post and Wide with their pixel sizes", async () => {
    phone(false);
    show(year);
    const group = screen.getByRole("group", { name: "For" });
    expect(within(group).getAllByRole("button").map((b) => b.textContent)).toEqual(["Story1080×1920", "Post1080×1080", "Wide1200×630"]);
    await userEvent.click(within(group).getByRole("button", { name: /^Post/ }));
    expect(card()).toHaveAttribute("data-shape", "square");
  });

  it("leads the card with the name and handle, and Show my name off removes both", async () => {
    phone(false);
    show(year);
    expect(card()).toHaveAccessibleName(expect.stringContaining("Mira, @mira.plays"));
    await userEvent.click(screen.getByRole("switch", { name: "Show my name" }));
    expect(card()).not.toHaveAccessibleName(expect.stringMatching(/Mira|mira\.plays/));
  });

  it("carries no exclamation mark", () => {
    phone(false);
    const { container } = show(year);
    expect(container.textContent).not.toContain("!");
  });
});

describe("share builder on a phone", () => {
  it("keeps Look, Lead with and Show my name behind Customise in a bottom sheet", async () => {
    phone(true);
    show(year);
    expect(screen.queryByRole("group", { name: "Look" })).toBeNull();
    expect(screen.getByRole("group", { name: "For" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Customise" }));
    const sheet = screen.getByRole("dialog", { name: "Customise your card" });
    for (const name of ["Look", "Lead with"]) expect(within(sheet).getByRole("group", { name })).toBeInTheDocument();
    await userEvent.click(within(sheet).getByRole("switch", { name: "Show my name" }));
    expect(card()).not.toHaveAccessibleName(expect.stringContaining("Mira"));
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("closes the sheet with Done", async () => {
    phone(true);
    show(year);
    await userEvent.click(screen.getByRole("button", { name: "Customise" }));
    await userEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("leads with Share and keeps Save image as a secondary action", () => {
    phone(true);
    show(year);
    expect(screen.getByRole("button", { name: "Share" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save image" })).toBeInTheDocument();
  });
});
