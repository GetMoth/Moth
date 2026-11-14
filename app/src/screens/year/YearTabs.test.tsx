import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { Year } from "./Year";

function Probe() {
  const { game } = useShell();
  return <div data-testid="card">{game ?? "none"}</div>;
}

async function open(tab: string) {
  const user = userEvent.setup();
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellProvider initialScreen="year" captureKeys={false}>
          <Year />
          <Probe />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  await screen.findByRole("button", { name: tab });
  await user.click(screen.getByRole("button", { name: tab }));
  return user;
}

afterEach(() => window.history.replaceState({}, "", "/"));

describe("Year 8b tabs", () => {
  it("Games follows the period: This month says so, This year says so", async () => {
    const user = await open("Games");
    expect(await screen.findByText("Your personal bests this month.")).toBeInTheDocument();
    await user.click(screen.getByLabelText("This year"));
    expect(await screen.findByText("Your personal bests this year.")).toBeInTheDocument();
  });

  it("shows six tabs", async () => {
    await open("Games");
    const nav = screen.getByRole("navigation", { name: "Year sections" });
    expect(within(nav).getAllByRole("button")).toHaveLength(6);
  });

  it("Games: key figures, record click opens the game, HLTB classes and treemap rects", async () => {
    const user = await open("Games");
    await user.click(screen.getByLabelText("This year"));
    for (const t of ["Where the hours went", "Every game, start to end", "You vs HowLongToBeat"]) expect(await screen.findByRole("region", { name: t })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Longest sitting/ }));
    await waitFor(() => expect(screen.getByTestId("card")).toHaveTextContent("1868140"));
    expect(document.querySelectorAll(".yr-hl-bar.faster").length).toBeGreaterThan(0);
    expect(document.querySelectorAll(".yr-hl-bar.slower").length).toBeGreaterThan(0);
    expect(document.querySelectorAll(".yr-hl.within").length).toBeGreaterThan(0);
    const tile = document.querySelector<HTMLElement>(".yr-tile")!;
    expect(tile.style.insetInlineStart).toBe("0%");
    expect(tile.style.height).toBe("100%");
    expect(tile.parentElement!.style.aspectRatio).not.toBe("");
  });

  it("Collection renders its charts", async () => {
    const user = await open("Collection");
    await user.click(screen.getByLabelText("This year"));
    for (const t of ["Coming in, going out", "What you added, what you played", "From shelf to screen", "New faces and old friends", "Short games, long games"]) expect(await screen.findByRole("region", { name: t })).toBeInTheDocument();
    expect(screen.getByText("Your collection in 2026")).toBeInTheDocument();
  });

  it("Stores renders its charts with the period segment, and devices live under Time", async () => {
    await open("Stores");
    for (const t of ["Stores", "Your library, by store"]) expect(await screen.findByRole("region", { name: t })).toBeInTheDocument();
    expect(screen.getByRole("radiogroup", { name: "Period" })).toBeInTheDocument();
    expect(document.querySelectorAll(".yr-store[data-top='true']")).toHaveLength(1);
  });

  it("an Other store keeps its description behind a button, and the library rows carry their columns", async () => {
    const user = userEvent.setup();
    await open("Stores");
    const info = await screen.findByRole("button", { name: "About Other" });
    const hint = document.getElementById(info.getAttribute("aria-controls")!)!;
    expect(hint).not.toHaveAttribute("data-shown");
    await user.click(info);
    expect(hint).toHaveAttribute("data-shown");
    expect(document.querySelectorAll(".yr-lib-row .yr-lib-cell").length).toBeGreaterThan(0);
  });

  it("Taste renders hero, genres and backlog", async () => {
    const user = await open("Taste");
    await user.click(screen.getByLabelText("This year"));
    expect(await screen.findByText("Your taste in 2026")).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Genre mix" })).toBeInTheDocument();
    expect(screen.getByText("Waiting in your backlog")).toBeInTheDocument();
    expect(document.querySelectorAll(".yr-genre[data-top='true']")).toHaveLength(1);
    expect(screen.getAllByText(/% match$/).length).toBeGreaterThan(0);
  });

  it.each([
    ["Games", /No games to chart yet/],
    ["Collection", /Nothing new has shown up in your stores since Moth started watching/],
    ["Stores", /No stores or devices to compare yet/],
    ["Taste", /Not enough play to read a taste from yet/],
  ])("%s shows its own empty line from the view when the year is empty", async (tab, line) => {
    window.history.replaceState({}, "", "/?scene=year-empty");
    await open(tab);
    expect(await screen.findByRole("status")).toHaveTextContent(line);
  });
});

describe("A tab that cannot be drawn", () => {
  it("shows a small notice, records the problem, and leaves the card and the other tabs alone", async () => {
    const base = fixtureApi();
    const recordProblem = vi.fn(() => Promise.resolve());
    const api = {
      ...base,
      recordProblem,
      getYearView: (query?: Parameters<typeof base.getYearView>[0]) =>
        base.getYearView(query).then((v) => ({ ...v, collection: { ...v.collection, flow: { ...v.collection.flow!, months: null as never } } })),
    };
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByRole("button", { name: "Collection" }));
    expect(await screen.findByText("This chart couldn't be drawn.")).toBeInTheDocument();
    expect(recordProblem).toHaveBeenCalledWith(expect.stringMatching(/^Year collection failed to draw/), expect.any(String));
    expect(screen.getByRole("heading", { name: "Year" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Games" }));
    expect(screen.queryByText("This chart couldn't be drawn.")).toBeNull();
  });

  it("changing the window retries a tab that crashed", async () => {
    const base = fixtureApi();
    const api = {
      ...base,
      getYearView: (query?: Parameters<typeof base.getYearView>[0]) =>
        base.getYearView(query).then((v) => (query?.window === "month" ? { ...v, platforms: null as never } : v)),
    };
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const user = userEvent.setup();
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await user.click(await screen.findByRole("button", { name: "Stores" }));
    expect(await screen.findByText("This chart couldn't be drawn.")).toBeInTheDocument();
    await user.click(await screen.findByRole("radio", { name: /This year/ }));
    await waitFor(() => expect(screen.queryByText("This chart couldn't be drawn.")).toBeNull());
  });
});
