import { screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setCoverUrls } from "../../components/coverImage";
import { forgetFocus } from "../../shell/focusMemory";
import { renderTv } from "./tvHarness";

beforeEach(() => {
  forgetFocus();
  window.history.replaceState({}, "", "/?tv=1");
  vi.spyOn(window.navigator, "onLine", "get").mockReturnValue(false);
});
afterEach(() => {
  vi.restoreAllMocks();
  setCoverUrls({});
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

describe("Offline on a TV (frame 1v)", () => {
  it("Library: the offline note, rows and names appear at once and the covers that never arrive are named tiles", async () => {
    setCoverUrls(Object.fromEntries(Array.from({ length: 400 }, (_, i) => [String(i), `art://localhost/${i}_cover.jpg`])));
    renderTv({}, "library");
    const note = await screen.findByRole("status");
    expect(note).toHaveTextContent("You're offline.");
    expect(note).toHaveTextContent("Covers load then too.");
    const shelves = await screen.findAllByRole("heading", { level: 2 });
    expect(shelves.length).toBeGreaterThan(0);
    await waitFor(() => expect(document.querySelectorAll("[data-focus-key^='lib:']").length).toBeGreaterThan(0));
    const first = document.querySelector<HTMLElement>("[data-focus-key^='lib:']")!;
    expect(within(first).getAllByText(/\S/).length).toBeGreaterThan(0);
    expect(document.querySelectorAll(".m-cover-name").length).toBeGreaterThan(0);
  });

  it("Tonight keeps its banner, now at TV size", async () => {
    renderTv({}, "tonight");
    expect(await screen.findByText("You're offline.")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Covers load then too.");
  });
});
