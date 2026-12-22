import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import parity from "../../../../moth-core/testdata/text_parity.json";
import { matchesQuery } from "./filtering";
import { Library } from "./Library";
import { takeSection } from "../settings/target";
import { layoutFor } from "../../shell/layout";
import { LayoutContext } from "../../shell/layoutContext";

function setup(overrides: Partial<MothApi> = {}) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    ...overrides,
    bulkUpdate: vi.fn(base.bulkUpdate.bind(base)),
    createShelf: vi.fn(base.createShelf.bind(base)),
    deleteShelf: vi.fn(base.deleteShelf.bind(base)),
  };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="library" captureKeys={false}>
          <Library />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

const names = () => Array.from(document.querySelectorAll(".lb-grid .m-cover")).map((b) => b.getAttribute("aria-label"));

beforeEach(() => localStorage.clear());
const unfolded = () => localStorage.setItem("moth.library.prefs", JSON.stringify({ collapsed: [] }));

describe("Library", () => {
  it("a failed first load shows the reason with a Retry that loads it", async () => {
    const base = fixtureApi();
    let fail = true;
    setup({ getLibraryView: () => (fail ? Promise.reject(new Error("Disk busy.")) : base.getLibraryView()) });
    expect(await screen.findByRole("heading", { name: "Your library didn't load" })).toBeInTheDocument();
    expect(screen.getByText("Disk busy.")).toBeInTheDocument();
    fail = false;
    await userEvent.setup().click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("button", { name: "Pentiment" })).toBeInTheDocument();
  });

  it("excludes hidden games by default and shows them under the Hidden filter", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    expect(screen.queryByRole("button", { name: "Microsoft Flight Simulator" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Filters" }));
    const panel = screen.getByRole("complementary", { name: "Library filters" });
    await user.click(within(panel).getByRole("checkbox", { name: /^Hidden/ }));
    expect(screen.getByRole("button", { name: "Microsoft Flight Simulator" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Pentiment" })).toBeNull();
  });

  it("keeps not-games out of the grid and lists them, with the way back, under Not games", async () => {
    const user = userEvent.setup();
    const api = setup();
    await screen.findByRole("button", { name: "Pentiment" });
    expect(screen.queryByRole("button", { name: "Hades Soundtrack" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Filters" }));
    const panel = screen.getByRole("complementary", { name: "Library filters" });
    await user.click(within(panel).getByRole("checkbox", { name: /^Not games/ }));
    expect(names()).toEqual(["Hades Soundtrack"]);
    expect(screen.getByText(/Soundtracks, DLC, tools and engines aren't counted as games/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Select Hades Soundtrack" }));
    await user.click(screen.getByRole("button", { name: "This is a game" }));
    expect(api.bulkUpdate).toHaveBeenCalledWith(["1145361"], { kind: "is_game" });
  });

  it("filters when a band stat is clicked and shows the match count", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: /^Dropped/ }));
    expect(names()).toEqual(["Dead Cells"]);
    expect(screen.getByText("1 match")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Remove filter Dropped" }));
    expect(names().length).toBeGreaterThan(20);
  });

  it("matches every search word as a substring", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.type(screen.getByRole("searchbox"), "hollow  steam");
    expect(names()).toContain("Hollow Knight");
    expect(names().every((n) => /Hollow/.test(n ?? ""))).toBe(true);
    expect(matchesQuery("a b c", "c a")).toBe(true);
    expect(matchesQuery("a b c", "c z")).toBe(false);
    for (const [haystack, query, want] of parity.search) expect(matchesQuery(haystack as string, query as string), `${query} in ${haystack}`).toBe(want);
  });

  it("orders by the view's ranks for each sort", async () => {
    const user = userEvent.setup();
    const api = setup();
    const view = await api.getLibraryView();
    await screen.findByRole("button", { name: "Pentiment" });
    for (const key of ["suggested", "installed", "recent", "least_left", "most_played", "a_to_z", "z_to_a"] as const) {
      await user.selectOptions(screen.getByRole("combobox", { name: "Sort" }), key);
      const expected = view.tiles.filter((t) => t.filter_keys.includes("all")).sort((a, b) => a.ranks[key] - b.ranks[key]).map((t) => t.name);
      expect(names()).toEqual(expected);
    }
  });

  it("selects games, shows the bulk bar and applies one bulk call with Undo", async () => {
    const user = userEvent.setup();
    const api = setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Select Tunic" }));
    await user.click(screen.getByRole("button", { name: "Select Celeste" }));
    expect(screen.getByText("2 selected")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Mark finished" }));
    await user.click(await screen.findByRole("button", { name: "Finished now" }));
    expect(api.bulkUpdate).toHaveBeenCalledTimes(1);
    expect(vi.mocked(api.bulkUpdate).mock.calls[0]?.[1]).toEqual({ kind: "finished" });
    expect(await screen.findByRole("button", { name: "Undo" })).toBeInTheDocument();
    expect(screen.queryByText("2 selected")).toBeNull();
  });

  it("marks a bulk of games finished before Moth, and Escape on the question does nothing", async () => {
    const user = userEvent.setup();
    const api = setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Select Tunic" }));
    await user.click(screen.getByRole("button", { name: "Mark finished" }));
    await user.keyboard("{Escape}");
    expect(api.bulkUpdate).not.toHaveBeenCalled();
    expect(screen.getByText("1 selected")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Mark finished" }));
    await user.click(await screen.findByRole("button", { name: "Finished before Moth" }));
    expect(vi.mocked(api.bulkUpdate).mock.calls[0]?.[1]).toEqual({ kind: "finished_before_moth" });
  });

  it("creates and deletes a shelf", async () => {
    unfolded();
    const user = userEvent.setup();
    const api = setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Filters" }));
    await user.type(screen.getByLabelText("New list name"), "Rainy");
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(api.createShelf).toHaveBeenCalledWith("Rainy");
    await user.click(await screen.findByRole("button", { name: "Delete list Rainy" }));
    expect(api.deleteShelf).toHaveBeenCalledWith("Rainy");
  });

  it("deleting a shelf that is ticked in the filters drops its chip", async () => {
    unfolded();
    const user = userEvent.setup();
    const api = setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Filters" }));
    await user.type(screen.getByLabelText("New list name"), "Rainy");
    await user.click(screen.getByRole("button", { name: "Add" }));
    await user.click(await screen.findByRole("checkbox", { name: /^Rainy/ }));
    expect(await screen.findByRole("button", { name: /Remove filter Rainy/ })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Delete list Rainy" }));
    expect(api.deleteShelf).toHaveBeenCalledWith("Rainy");
    await waitFor(() => expect(screen.queryByRole("button", { name: /Remove filter Rainy/ })).toBeNull());
  });

  it("toggles between covers and list and remembers it", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByLabelText("List"));
    expect(screen.getAllByRole("listitem").length).toBeGreaterThan(20);
    expect(JSON.parse(localStorage.getItem("moth.library.prefs") ?? "{}")).toMatchObject({ view: "list" });
    await user.click(screen.getByLabelText("Covers"));
    expect(screen.queryAllByRole("listitem")).toHaveLength(0);
  });

  it("says the library is empty when there are no games at all, and offers Add a game", async () => {
    const base = fixtureApi();
    const view = await base.getLibraryView();
    setup({ getLibraryView: async () => ({ ...view, tiles: [] }) });
    expect(await screen.findByText("Your library is empty")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add a game" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Connect a store" }));
    expect(takeSection()).toBe("stores");
  });

  it("keeps focus inside the phone filters sheet and gives it back when it closes", async () => {
    const base = fixtureApi();
    render(
      <ApiContext.Provider value={base}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <LayoutContext.Provider value={layoutFor(412)}>
              <Library />
            </LayoutContext.Provider>
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const button = await screen.findByRole("button", { name: /Filters/ });
    await userEvent.click(button);
    const sheet = screen.getByRole("dialog", { name: "Filters" });
    expect(sheet.contains(document.activeElement)).toBe(true);
    await userEvent.tab({ shift: true });
    expect(sheet.contains(document.activeElement)).toBe(true);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Filters" })).toBeNull();
    expect(button).toHaveFocus();
  });

  it("shows the empty state for a search with no match and clears it", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.type(screen.getByRole("searchbox"), "zzzz");
    expect(screen.getByText(/Nothing matches/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "clear them all" }));
    await waitFor(() => expect(names().length).toBeGreaterThan(20));
  });

  it("lifts installed games to the top of Suggested first, which stays the default", async () => {
    setup();
    const view = await fixtureApi().getLibraryView();
    await screen.findByRole("button", { name: "Pentiment" });
    expect(screen.getByRole("combobox", { name: "Sort" })).toHaveValue("suggested");
    const shown = names();
    const installed = new Set(view.tiles.filter((t) => t.installed).map((t) => t.name));
    const flags = shown.map((n) => installed.has(n ?? ""));
    expect(flags.indexOf(false)).toBe(installed.size);
    expect(flags.lastIndexOf(true)).toBe(installed.size - 1);
  });

  it("shows where each game is owned: a store bar named for the screen reader, and a logo pill in store order", async () => {
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    const bars = screen.getAllByRole("img", { name: /^On / });
    expect(bars.length).toBeGreaterThan(0);
    for (const bar of bars) {
      expect(bar).toHaveAttribute("title", bar.getAttribute("aria-label"));
      expect(bar.closest(".lb-tile")!.querySelectorAll(".lb-stores .m-brand-tile")).toHaveLength(bar.querySelectorAll("i").length);
    }
  });

  it("badges installed games with Rust's words, in covers and in the list", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    expect(screen.getAllByRole("img", { name: "Installed · Steam" }).length).toBeGreaterThan(0);
    expect(screen.getAllByRole("img", { name: "Installed · Added by hand" })).toHaveLength(1);
    await user.click(screen.getByLabelText("List"));
    expect(screen.getAllByRole("img", { name: "Installed · GOG" })).toHaveLength(1);
  });

  it("shows Installed as its own stat and filter, not a segment of the status split", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    const band = screen.getByRole("region", { name: "Library summary" });
    expect(band.querySelectorAll(".lb-split-seg")).toHaveLength(7);
    await user.click(within(band).getByRole("button", { name: /^Installed/ }));
    expect(names()).toHaveLength(8);
    expect(screen.getByRole("button", { name: "Remove filter Installed" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^Filters/ }));
    const panel = screen.getByRole("complementary", { name: "Library filters" });
    expect(within(panel).getByRole("checkbox", { name: /^Installed\s*8/ })).toBeChecked();
  });

  it("shows games with any ticked value in a section and every section at once", async () => {
    unfolded();
    const user = userEvent.setup();
    const api = setup();
    const view = await api.getLibraryView();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Filters" }));
    const panel = screen.getByRole("complementary", { name: "Library filters" });
    const status = within(panel).getByRole("region", { name: "Status" });
    await user.click(within(status).getByRole("checkbox", { name: /^Dropped/ }));
    await user.click(within(status).getByRole("checkbox", { name: /^Finished/ }));
    const either = view.tiles.filter((t) => t.status === "dropped" || t.status === "finished").map((t) => t.name);
    expect(new Set(names())).toEqual(new Set(either));
    const genre = within(panel).getByRole("region", { name: "Genre" });
    await user.click(within(genre).getByRole("checkbox", { name: /^Roguelike/ }));
    const both = view.tiles.filter((t) => (t.status === "dropped" || t.status === "finished") && t.genres.includes("Roguelike")).map((t) => t.name);
    expect(both.length).toBeGreaterThan(0);
    expect(new Set(names())).toEqual(new Set(both));
    expect(within(status).getByRole("button", { name: /Status\s*2/ })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Remove filter Roguelike" }));
    expect(new Set(names())).toEqual(new Set(either));
  });

  it("filters by what the store says a game supports and runs on", async () => {
    unfolded();
    const user = userEvent.setup();
    const api = setup();
    const view = await api.getLibraryView();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Filters" }));
    const panel = screen.getByRole("complementary", { name: "Library filters" });
    await user.click(within(within(panel).getByRole("region", { name: "Features" })).getByRole("checkbox", { name: /^Co-op/ }));
    await user.click(within(within(panel).getByRole("region", { name: "Platform" })).getByRole("checkbox", { name: /^Linux/ }));
    const expected = view.tiles.filter((t) => t.filter_keys.includes("all") && t.features.includes("Co-op") && t.platforms.includes("Linux")).map((t) => t.name);
    expect(expected).toEqual(["Stardew Valley"]);
    expect(names()).toEqual(expected);
  });

  it("sorts from the panel's radios, in step with the toolbar", async () => {
    unfolded();
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Filters" }));
    const sortBy = screen.getByRole("radiogroup", { name: "Sort by" });
    expect(within(sortBy).getByRole("radio", { name: "Suggested first" })).toBeChecked();
    await user.click(within(sortBy).getByRole("radio", { name: "Z to A" }));
    expect(screen.getByRole("combobox", { name: "Sort" })).toHaveValue("z_to_a");
    const shown = names().map((n) => n ?? "");
    expect(shown).toEqual([...shown].sort((a, b) => b.localeCompare(a, "en", { sensitivity: "base" })));
  });

  it("folds a section and remembers it", async () => {
    unfolded();
    const user = userEvent.setup();
    setup();
    await screen.findByRole("button", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "Filters" }));
    const genre = screen.getByRole("region", { name: "Genre" });
    const head = within(genre).getByRole("button", { name: "Genre" });
    expect(head).toHaveAttribute("aria-expanded", "true");
    await user.click(head);
    expect(head).toHaveAttribute("aria-expanded", "false");
    expect(within(genre).queryAllByRole("checkbox")).toHaveLength(0);
    expect(JSON.parse(localStorage.getItem("moth.library.prefs") ?? "{}")).toMatchObject({ collapsed: ["genres"] });
  });

  it("refetches when the installed list changes", async () => {
    const listeners = new Set<() => void>();
    const base = fixtureApi();
    const getLibraryView = vi.fn(base.getLibraryView.bind(base));
    setup({
      getLibraryView,
      onInstalledChanged: (cb) => {
        listeners.add(cb);
        return () => void listeners.delete(cb);
      },
    });
    await screen.findByRole("button", { name: "Pentiment" });
    const before = getLibraryView.mock.calls.length;
    act(() => listeners.forEach((cb) => cb()));
    await waitFor(() => expect(getLibraryView.mock.calls.length).toBeGreaterThan(before));
  });
});
