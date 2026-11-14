import { act, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { forgetFocus } from "../shell/focusMemory";
import { renderTv } from "../screens/tonight/tvHarness";

beforeEach(() => {
  forgetFocus();
  localStorage.clear();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

const panel = (id: string) => document.querySelector<HTMLElement>(`[data-panel="${id}"]`)!;
const bar = () => screen.queryByRole("navigation", { name: "Controller buttons" })?.textContent ?? "";

async function focusFirstPanel() {
  const tv = renderTv({}, "year");
  await screen.findByRole("heading", { name: "Year" });
  await waitFor(() => expect(panel("ov_went")).not.toBeNull());
  act(() => panel("ov_went").querySelector<HTMLElement>(".pn-title button")!.focus());
  return tv;
}

describe("Arranging panels on the pad", () => {
  it("X picks up the focused panel, LB narrows it, LT shortens it, A keeps the change", async () => {
    const tv = await focusFirstPanel();
    await waitFor(() => expect(bar()).toContain("Arrange"));
    tv.press("x");
    await waitFor(() => expect(panel("ov_went")).toHaveAttribute("data-arranging", "true"));
    await waitFor(() => expect(bar()).toContain("Narrower"));
    tv.press("lb");
    tv.press("lt");
    await waitFor(() => expect(panel("ov_went").style.getPropertyValue("--pn-h")).not.toBe(""));
    expect(screen.getByRole("heading", { name: "Year" })).toBeInTheDocument();
    tv.press("a");
    await waitFor(() => expect(panel("ov_went")).not.toHaveAttribute("data-arranging"));
    expect(panel("ov_went")).not.toHaveAttribute("data-open");
    expect(JSON.parse(localStorage.getItem("moth-v24-panels") ?? "{}").cols.overview.ov_went).toBeDefined();
  });

  it("B puts everything back", async () => {
    const tv = await focusFirstPanel();
    await waitFor(() => expect(bar()).toContain("Arrange"));
    tv.press("x");
    await waitFor(() => expect(panel("ov_went")).toHaveAttribute("data-arranging", "true"));
    tv.press("rt");
    await waitFor(() => expect(panel("ov_went").style.getPropertyValue("--pn-h")).not.toBe(""));
    tv.press("b");
    await waitFor(() => expect(panel("ov_went")).not.toHaveAttribute("data-arranging"));
    expect(panel("ov_went").style.getPropertyValue("--pn-h")).toBe("");
  });
});
