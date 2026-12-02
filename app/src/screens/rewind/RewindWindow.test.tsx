import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderApp } from "../../testApp";

afterEach(() => {
  vi.restoreAllMocks();
});

async function open() {
  renderApp("year");
  await userEvent.click(await screen.findByRole("button", { name: "Play the August recap" }));
  await screen.findByRole("dialog", { name: "Monthly recap" });
}

describe("one slide at a time", () => {
  it("keeps a single chapter mounted, so only its effects run, and swaps it on navigation", async () => {
    await open();
    const ids = () => Array.from(document.querySelectorAll<HTMLElement>(".rw-slide")).map((s) => s.dataset.rw);
    expect(ids()).toEqual(["1"]);
    await userEvent.click(screen.getAllByRole("button").filter((b) => b.classList.contains("rw-seg"))[5]!);
    await waitFor(() => expect(ids()).toEqual(["7"]));
    expect(document.querySelectorAll("[data-rw-index], .rw-scroller")).toHaveLength(0);
  });
});

describe("underlay", () => {
  it("hides the screen while Rewind is open and restores scroll and state on close", async () => {
    const scrollTo = vi.fn();
    vi.stubGlobal("scrollTo", scrollTo);
    window.scrollTo = scrollTo as unknown as typeof window.scrollTo;
    Object.defineProperty(window, "scrollY", { value: 240, configurable: true });
    renderApp("year");
    const play = await screen.findByRole("button", { name: "Play the August recap" });
    window.dispatchEvent(new Event("scroll"));
    const shell = document.querySelector(".m-shell")!;
    const main = document.querySelector("main")!;
    expect(shell.hasAttribute("data-under-rewind")).toBe(false);
    await userEvent.click(play);
    await screen.findByRole("dialog", { name: "Monthly recap" });
    expect(shell.getAttribute("data-under-rewind")).toBe("true");
    expect(main.hasAttribute("inert")).toBe(true);
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Monthly recap" })).toBeNull());
    expect(shell.hasAttribute("data-under-rewind")).toBe(false);
    expect(main.hasAttribute("inert")).toBe(false);
    expect(scrollTo).toHaveBeenCalledWith({ top: 240 });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Play the August recap" }));
    expect(main.contains(screen.getByRole("navigation", { name: "Stats sections" }))).toBe(true);
  });
});
