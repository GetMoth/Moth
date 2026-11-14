import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { renderApp } from "../testApp";

const wide = window.innerWidth;
const setWidth = (w: number) => Object.defineProperty(window, "innerWidth", { configurable: true, value: w });

describe("phone layout", () => {
  beforeEach(() => setWidth(390));
  afterEach(() => setWidth(wide));

  it("docks the Log strip above the tabs and opens Quick log", async () => {
    renderApp("tonight");
    const strip = await screen.findByRole("button", { name: /Log play/ });
    expect(strip.closest(".m-log-strip")).not.toBeNull();
    await userEvent.setup().click(strip);
    await waitFor(() => expect(screen.queryByRole("button", { name: /Log play/ })).toBeNull());
  });

  it("opens Quick log in timer mode from the strip's Timer button and starts a timer", async () => {
    const playTimer = vi.fn(() => Promise.resolve({} as never));
    renderApp("tonight", { playTimer });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Timer" }));
    expect(await screen.findByText(/Timer instead of a length/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Log a length instead" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Start timer" }));
    await waitFor(() => expect(playTimer).toHaveBeenCalledTimes(1));
  });

  it("has no Log strip on a desktop width", async () => {
    setWidth(1280);
    renderApp("tonight");
    await screen.findByRole("button", { name: "Your profile" });
    expect(screen.queryByRole("button", { name: /Log play/ })).toBeNull();
  });

  it("shows the search button only on Tonight and drops the support heart", async () => {
    renderApp("tonight");
    await screen.findByRole("button", { name: /Log play/ });
    expect(document.querySelector(".m-hdr-search")).not.toBeNull();
    expect(screen.queryByRole("button", { name: /support/i })).toBeNull();
  });

  it("opens You from the avatar and leaves it through the tabs", async () => {
    renderApp("tonight");
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: /^You/ }));
    const you = await screen.findByRole("region", { name: "You" });
    expect(within(you).getByRole("heading", { name: "You" })).toBeInTheDocument();
    expect(within(you).queryByText(/sign in/i)).toBeNull();
    expect(within(you).queryByText(/support/i)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Tonight" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "You" })).toBeNull());
  });

  it("pull-down search filters the library by name, says when nothing matches and clears", async () => {
    renderApp("tonight");
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Search your library" }));
    const field = screen.getByRole("searchbox", { name: "Search your library" });
    expect(field).toHaveFocus();
    await user.type(field, "zzzzqq");
    expect(await screen.findByText("No game matches")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear search" }));
    expect(field).toHaveValue("");
    expect(screen.queryByText("No game matches")).toBeNull();
    await user.type(field, "{Escape}");
    expect(await screen.findByRole("button", { name: "Search your library" })).toBeInTheDocument();
  });

  it("pull-down search lists a matching game", async () => {
    renderApp("tonight");
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Search your library" }));
    await user.type(screen.getByRole("searchbox", { name: "Search your library" }), "a");
    const list = await screen.findByRole("list", { name: "Results" });
    expect(within(list).getAllByRole("button").length).toBeGreaterThan(0);
  });
});
