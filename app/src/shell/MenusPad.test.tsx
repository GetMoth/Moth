import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { forgetFocus } from "./focusMemory";
import { renderTv } from "../screens/tonight/tvHarness";

let restore: (() => void) | null = null;

/** jsdom has no layout: stack every control one under the other so the D-pad has somewhere to go. */
function stackLayout() {
  const original = HTMLElement.prototype.getBoundingClientRect;
  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    const all = Array.from(document.querySelectorAll("button, input, [tabindex]"));
    const i = Math.max(0, all.indexOf(this));
    return { x: 10, y: i * 100, left: 10, top: i * 100, width: 200, height: 64, right: 210, bottom: i * 100 + 64, toJSON: () => ({}) } as DOMRect;
  };
  restore = () => void (HTMLElement.prototype.getBoundingClientRect = original);
}

beforeEach(() => {
  forgetFocus();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  restore?.();
  restore = null;
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

const bar = () => screen.queryByRole("navigation", { name: "Controller buttons" })?.textContent ?? "";

async function start() {
  const tv = renderTv({}, "tonight");
  await screen.findByRole("heading", { name: /night/i });
  await waitFor(() => expect(tv.shell.current).not.toBeNull());
  return tv;
}

describe("the Needs-you inbox on the pad", () => {
  it("View opens it with focus on the first action, the D-pad moves between actions, View and B close it", async () => {
    stackLayout();
    const tv = await start();
    tv.press("view");
    const inbox = await screen.findByRole("dialog", { name: "Notifications" });
    const actions = () => Array.from(inbox.querySelectorAll<HTMLElement>(".m-inbox-actions button"));
    await waitFor(() => expect(actions().length).toBeGreaterThan(2));
    await waitFor(() => expect(document.activeElement).toBe(actions()[0]));
    await waitFor(() => expect(bar()).toContain("Close"));
    tv.press("down");
    expect(inbox.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(actions()[1]);
    tv.press("down");
    expect(document.activeElement).toBe(actions()[2]);
    tv.press("up");
    expect(document.activeElement).toBe(actions()[1]);
    tv.press("view");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Notifications" })).toBeNull());
    tv.press("view");
    const reopened = await screen.findByRole("dialog", { name: "Notifications" });
    await waitFor(() => expect(reopened.contains(document.activeElement)).toBe(true));
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Notifications" })).toBeNull());
  });

  it("A presses the focused action", async () => {
    stackLayout();
    const base = fixtureApi();
    const placeAllSuggested = vi.fn((...a: Parameters<MothApi["placeAllSuggested"]>) => base.placeAllSuggested(...a));
    const tv = renderTv({ placeAllSuggested } as Partial<MothApi>, "tonight");
    await screen.findByRole("heading", { name: /night/i });
    tv.press("view");
    const inbox = await screen.findByRole("dialog", { name: "Notifications" });
    const suggested = (await within(inbox).findAllByRole("button", { name: "Use the suggested days" }))[0]!;
    act(() => suggested.focus());
    tv.press("a");
    await waitFor(() => expect(placeAllSuggested).toHaveBeenCalled());
  });
});

describe("the command list on the pad", () => {
  it("Menu opens it from anywhere, the D-pad moves the highlight, Menu and B close it", async () => {
    const tv = await start();
    tv.press("menu");
    const list = await screen.findByRole("listbox", { name: "Results" });
    await waitFor(() => expect(bar()).toContain("Search"));
    const options = () => within(list).getAllByRole("option");
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
    tv.press("down");
    tv.press("down");
    await waitFor(() => expect(options()[2]).toHaveAttribute("aria-selected", "true"));
    expect(options()[0]).toHaveAttribute("aria-selected", "false");
    tv.press("up");
    await waitFor(() => expect(options()[1]).toHaveAttribute("aria-selected", "true"));
    tv.press("menu");
    await waitFor(() => expect(screen.queryByRole("listbox", { name: "Results" })).toBeNull());
    tv.press("menu");
    await screen.findByRole("listbox", { name: "Results" });
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("listbox", { name: "Results" })).toBeNull());
  });

  it("Y types into the search box on the on-screen keyboard, the list narrows and A runs the match", async () => {
    const tv = await start();
    const run = vi.fn();
    act(() => tv.shell.current!.commands.set("test", [{ id: "zq", label: "Zebra quest command", run }]));
    tv.press("menu");
    const list = await screen.findByRole("listbox", { name: "Results" });
    const all = within(list).getAllByRole("option").length;
    tv.press("y");
    const keyboard = await screen.findByRole("group", { name: "On-screen keyboard" });
    for (const ch of "zebra") {
      act(() => keyboard.querySelector<HTMLElement>(`[data-key="${ch}"]`)!.focus());
      tv.press("a");
    }
    await waitFor(() => expect(within(screen.getByRole("listbox", { name: "Results" })).getAllByRole("option").length).toBeLessThan(all));
    tv.press("b");
    await waitFor(() => expect(screen.queryByRole("group", { name: "On-screen keyboard" })).toBeNull());
    expect(screen.getByRole("listbox", { name: "Results" })).toBeInTheDocument();
    tv.press("a");
    await waitFor(() => expect(run).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.queryByRole("listbox", { name: "Results" })).toBeNull());
  });
});
