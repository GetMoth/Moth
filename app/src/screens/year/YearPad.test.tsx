import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { forgetFocus, rememberedFocus } from "../../shell/focusMemory";
import { renderTv } from "../tonight/tvHarness";

beforeEach(() => {
  forgetFocus();
  window.history.replaceState({}, "", "/?tv=1");
});
afterEach(() => {
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

const focusedKey = () => document.activeElement?.getAttribute("data-focus-key");
const keyOf = (key: string) =>
  document.querySelector<HTMLElement>(`[data-focus-key="${key}"]`);
const focusKey = (key: string) => {
  const el = keyOf(key);
  expect(el, key).not.toBeNull();
  act(() => el!.focus());
  return el!;
};
const currentTab = () =>
  within(screen.getByRole("navigation", { name: "Year sections" })).getByRole(
    "button",
    { current: "page" },
  ).textContent;
const bar = () =>
  screen.queryByRole("navigation", { name: "Controller buttons" })
    ?.textContent ?? "";
const figure = (chart: string) => {
  const card = screen.getByRole("region", { name: chart });
  return {
    value: card.querySelector(".m-key-figure-value")!.textContent,
    label: card.querySelector(".m-key-figure-label")!.textContent,
  };
};

async function start(tab = "Overview") {
  const tv = renderTv({}, "year");
  await screen.findByRole("heading", { name: "Year" });
  await waitFor(() => expect(focusedKey()).toBe("yr:rewind"));
  if (tab !== "Overview") {
    for (let i = 0; i < 7 && currentTab() !== tab; i++) tv.press("rt");
    await waitFor(() => expect(currentTab()).toBe(tab));
  }
  return tv;
}

describe("Year on the pad: tabs and focus", () => {
  it("focus starts on the Rewind button and A plays it", async () => {
    const tv = await start();
    expect(document.activeElement).toHaveTextContent(/Rewind/);
    expect(document.activeElement).toHaveAttribute("data-pad-start");
    await waitFor(() => expect(bar()).toContain("Play your Rewind"));
    tv.press("a");
    expect(await screen.findByRole("dialog", { name: /Rewind/ })).toBeInTheDocument();
  });

  it("LT and RT switch the tabs without moving focus, and stop at the ends", async () => {
    const tv = await start();
    expect(currentTab()).toBe("Overview");
    tv.press("rt");
    await waitFor(() => expect(currentTab()).toBe("Time"));
    expect(focusedKey()).toBe("yr:rewind");
    tv.press("rt");
    await waitFor(() => expect(currentTab()).toBe("Games"));
    tv.press("lt");
    tv.press("lt");
    await waitFor(() => expect(currentTab()).toBe("Overview"));
    tv.press("lt");
    expect(currentTab()).toBe("Overview");
    expect(focusedKey()).toBe("yr:rewind");
  });

  it("the prompt bar names the tabs the triggers go to", async () => {
    const tv = await start();
    await waitFor(() => expect(bar()).toContain("Time"));
    expect(bar()).not.toContain("Previous tab");
    tv.press("rt");
    await waitFor(() => expect(bar()).toContain("Overview"));
  });

  it("the tab list is not a D-pad stop but the period chips are", async () => {
    await start();
    expect(
      screen
        .getByRole("navigation", { name: "Year sections" })
        .closest("[data-pad-skip]"),
    ).not.toBeNull();
    const period = screen.getByRole("radiogroup", { name: "Period" });
    expect(period.closest("[data-pad-skip]")).toBeNull();
  });

  it("each tab remembers its own focus", async () => {
    const tv = await start("Time");
    await screen.findByRole("region", { name: "Hours by month" });
    focusKey("yr:months:3");
    tv.press("rt");
    await waitFor(() => expect(currentTab()).toBe("Games"));
    await waitFor(() => expect(focusedKey()).toBe("yr:rewind"));
    tv.press("lt");
    await waitFor(() => expect(currentTab()).toBe("Time"));
    await waitFor(() => expect(focusedKey()).toBe("yr:rewind"));
    act(() => keyOf("yr:months:3")!.focus());
    tv.press("rt");
    tv.press("lt");
    expect(currentTab()).toBe("Time");
  });

  it("each tab keeps the stop that last had focus inside it while you move across the other tabs", async () => {
    const tv = await start("Time");
    await screen.findByRole("region", { name: "Hours by month" });
    focusKey("yr:months:3");
    for (const t of ["Games", "Collection", "Stores", "Taste"]) {
      tv.press("rt");
      await waitFor(() => expect(currentTab()).toBe(t));
    }
    expect(rememberedFocus("year:time")).toBe("yr:months:3");
  });
});

describe("Year on the pad: charts", () => {
  it("left and right step through the month bars and the key figure follows focus", async () => {
    const tv = await start("Time");
    await screen.findByRole("region", { name: "Hours by month" });
    const headline = figure("Hours by month");
    const first = focusKey("yr:months:0");
    expect(first).toHaveAttribute(
      "aria-label",
      expect.stringMatching(/Jan, [\d.]+h/),
    );
    expect(figure("Hours by month").value).toBe(
      first.querySelector(".yr-bar > span")?.textContent,
    );
    tv.press("right");
    expect(focusedKey()).toBe("yr:months:1");
    const second = figure("Hours by month");
    expect(second.label).toBe("Feb");
    expect(second).not.toEqual(headline);
    expect(
      screen
        .getByRole("region", { name: "Hours by month" })
        .querySelector(".yr-readout"),
    ).toHaveTextContent("Feb");
    tv.press("left");
    tv.press("left");
    expect(focusedKey()).toBe("yr:months:0");
  });

  it("the key figure returns to the headline when focus leaves the chart", async () => {
    await start("Time");
    await screen.findByRole("region", { name: "Hours by month" });
    const headline = figure("Hours by month");
    focusKey("yr:months:2");
    expect(figure("Hours by month")).not.toEqual(headline);
    act(() => keyOf("yr:rewind")!.focus());
    expect(figure("Hours by month")).toEqual(headline);
    expect(document.querySelector(".yr-readout")).toBeNull();
  });

  it("every bar of the month chart carries its value as an accessible name and a visible label", async () => {
    await start("Time");
    await screen.findByRole("region", { name: "Hours by month" });
    const stops = Array.from(
      document.querySelectorAll<HTMLElement>("[data-chart='months']"),
    );
    expect(stops.length).toBeGreaterThan(6);
    for (const s of stops) {
      expect(s.getAttribute("aria-label")).toMatch(/, [\d.]+h$/);
      expect(s.querySelector(".yr-bar > span")?.textContent).toMatch(/h$/);
      expect(s).toHaveAttribute("tabindex", "0");
    }
  });

  it("the heat map steps a week left and right and a day up and down, and the figure follows", async () => {
    const tv = await start("Time");
    await screen.findByRole("region", { name: "Day by day" });
    const cells = Array.from(
      document.querySelectorAll<HTMLElement>("[data-chart='heat']"),
    );
    const origin = cells.find(
      (c) => c.dataset.col === "1" && c.dataset.row === "3",
    )!;
    act(() => origin.focus());
    tv.press("right");
    expect(document.activeElement).toHaveAttribute("data-col", "2");
    expect(document.activeElement).toHaveAttribute("data-row", "3");
    tv.press("down");
    expect(document.activeElement).toHaveAttribute("data-col", "2");
    expect(document.activeElement).toHaveAttribute("data-row", "4");
    tv.press("left");
    tv.press("up");
    expect(document.activeElement).toBe(origin);
    expect(document.activeElement).toHaveAttribute("data-col", "1");
    expect(document.activeElement).toHaveAttribute("data-row", "3");
    const tip = (document.activeElement as HTMLElement).getAttribute(
      "aria-label",
    )!;
    expect(figure("Day by day").label).toBe(tip.split(", ")[0]);
  });

  it("the heat map leaves the chart at its top and bottom rows and stays put at the first week", async () => {
    const tv = await start("Time");
    await screen.findByRole("region", { name: "Day by day" });
    const first = document.querySelector<HTMLElement>(
      "[data-chart='heat'][data-col='0']",
    )!;
    act(() => first.focus());
    for (let i = 0; i < 3; i++) tv.press("left");
    expect(document.activeElement).toBe(first);
  });

  it("device rows step with up and down, and the key figure follows", async () => {
    const tv = await start("Time");
    await screen.findByRole("region", { name: "Where you played" });
    const headline = figure("Where you played");
    const first = focusKey("yr:devices:0");
    expect(figure("Where you played")).not.toEqual(headline);
    expect(figure("Where you played").label).toBe(first.dataset.chartLabel);
    const rows = document.querySelectorAll("[data-chart='devices']").length;
    for (let i = 0; i < rows; i++) tv.press("down");
    expect(focusedKey()).toBe(`yr:devices:${rows - 1}`);
    expect(figure("Where you played").label).toBe(
      (document.activeElement as HTMLElement).dataset.chartLabel,
    );
    for (let i = 0; i < rows; i++) tv.press("up");
    expect(document.activeElement).toBe(first);
  });

  it("the desktop draws no stops on the charts", async () => {
    document.documentElement.removeAttribute("data-tv");
    window.history.replaceState({}, "", "/");
    const { render } = await import("@testing-library/react");
    const { ApiContext } = await import("../../api");
    const { fixtureApi } = await import("../../api/fixture");
    const { ToastProvider } = await import("../../components/Toast");
    const { ShellProvider } = await import("../../shell/ShellProvider");
    const { Year } = await import("./Year");
    const userEvent = (await import("@testing-library/user-event")).default;
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <Year />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await userEvent
      .setup()
      .click(await screen.findByRole("button", { name: "Time" }));
    await screen.findByRole("region", { name: "Hours by month" });
    expect(document.querySelector("[data-chart], [data-focus-key]")).toBeNull();
    expect(document.querySelector(".yr-readout")).toBeNull();
  });
});
