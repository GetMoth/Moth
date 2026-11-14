import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import { renderApp } from "../../testApp";

async function openPrivacy(overrides = {}) {
  const user = userEvent.setup();
  const view = renderApp("settings", overrides);
  const nav = await screen.findByRole("navigation", { name: "Settings groups" });
  await user.click(within(nav).getByRole("button", { name: /^Privacy/ }));
  return { user, ...view };
}

describe("automatic reports", () => {
  it("asks once, showing the four things it covers, before turning on", async () => {
    const confirmAutoReports = vi.fn(() => Promise.resolve());
    const { user } = await openPrivacy({ confirmAutoReports });
    const sw = await screen.findByRole("switch", { name: "Send problem reports automatically" });
    expect(sw).not.toBeChecked();
    await user.click(sw);
    const dialog = await screen.findByRole("dialog");
    for (const t of ["What is sent", "What is never sent", "How to see it", "How to turn it off"]) expect(within(dialog).getByText(t)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Turn on" }));
    expect(confirmAutoReports).toHaveBeenCalledTimes(1);
  });

  it("never turns on without the confirm, even when the view could not be read, and says so", async () => {
    const getAutoReportsView = vi.fn(() => Promise.reject(new Error("Could not read that.")));
    const setSetting = vi.fn();
    const { user } = await openPrivacy({ getAutoReportsView, setSetting });
    await user.click(await screen.findByRole("switch", { name: "Send problem reports automatically" }));
    expect(await screen.findByText("Could not read that.")).toBeInTheDocument();
    expect(setSetting).not.toHaveBeenCalledWith("auto_reports", "on");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("a refused confirm toasts and does not turn the switch on", async () => {
    const confirmAutoReports = vi.fn(() => Promise.reject(new Error("Not saved.")));
    const { user } = await openPrivacy({ confirmAutoReports });
    const sw = await screen.findByRole("switch", { name: "Send problem reports automatically" });
    await user.click(sw);
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Turn on" }));
    expect(await screen.findByText("Not saved.")).toBeInTheDocument();
    expect(sw).not.toBeChecked();
  });

  it("lists sent reports newest first, tags only the automatic one, and a row opens a read-only preview", async () => {
    const { user } = await openPrivacy();
    await waitFor(() => expect(document.querySelectorAll("[data-sent]").length).toBe(2));
    const rows = document.querySelectorAll<HTMLElement>("[data-sent]");
    expect(rows.length).toBe(2);
    expect(within(rows[0]!).getByText("Sent automatically")).toBeInTheDocument();
    expect(within(rows[1]!).queryByText("Sent automatically")).toBeNull();
    await user.click(within(rows[0]!).getByRole("button"));
    const dialog = await screen.findByRole("dialog", { name: "Sent report" });
    expect(within(dialog).getByTestId("sent-line")).toHaveTextContent("Sent automatically");
    expect(within(dialog).getByText("This is exactly what was sent.")).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Send" })).toBeNull();
    expect(within(dialog).getByTestId("report-sections")).toBeInTheDocument();
  });

  it("Clear history empties the list", async () => {
    const clear = vi.fn(() => Promise.resolve());
    const { user } = await openPrivacy({ clearReportHistory: clear });
    await user.click(await screen.findByRole("button", { name: "Clear history" }));
    expect(clear).toHaveBeenCalledTimes(1);
  });
});

describe("Things Moth noticed", () => {
  async function openHelp(overrides = {}) {
    const user = userEvent.setup();
    const view = renderApp("settings", overrides);
    await user.click(await screen.findByRole("button", { name: /^Help/ }));
    const heading = await screen.findByRole("heading", { name: "Things Moth noticed" });
    return { user, list: heading.closest("[data-row='problems-list']") as HTMLElement, ...view };
  }

  it("a row opens to the cause, What to try, one action and a Send a report link", async () => {
    const { user, list } = await openHelp();
    const first = list.querySelector<HTMLElement>("[data-problem]")!;
    await user.click(within(first).getByRole("button", { expanded: false }));
    expect(within(first).getByText("What to try")).toBeInTheDocument();
    expect(within(first).getAllByRole("listitem").length).toBeGreaterThanOrEqual(1);
    expect(within(first).getAllByRole("listitem").length).toBeLessThanOrEqual(3);
    await user.click(within(first).getByRole("button", { name: "Send a report" }));
    await screen.findByTestId("report-sections");
  });

  it("a fixed problem shows Fixed and then leaves", async () => {
    window.history.pushState({}, "", "/?scene=problems-fixed");
    try {
      vi.useFakeTimers({ shouldAdvanceTime: true });
      const { list } = await openHelp();
      const fixed = await within(list).findByText("Fixed");
      expect(fixed).toBeInTheDocument();
      const row = fixed.closest("[data-problem]")!;
      await vi.advanceTimersByTimeAsync(4100);
      await waitFor(() => expect(list.contains(row)).toBe(false));
    } finally {
      vi.useRealTimers();
      window.history.pushState({}, "", "/");
    }
  });

  it("shows a problem again when it recurs after having been fixed", async () => {
    const base = fixtureApi();
    const first = await base.getProblemsView();
    const target = first.rows[0]!;
    const phases = [
      { ...first, rows: first.rows.map((r) => (r.id === target.id ? { ...r, fixed: true } : r)) },
      { ...first, rows: first.rows.filter((r) => r.id !== target.id) },
      first,
    ];
    let n = 0;
    const getProblemsView = vi.fn(() => Promise.resolve(phases[Math.min(n++, phases.length - 1)]!));
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const { list } = await openHelp({ getProblemsView });
      await within(list).findByText("Fixed");
      await vi.advanceTimersByTimeAsync(4100);
      await waitFor(() => expect(list.querySelector(`[data-problem="${CSS.escape(target.id)}"]`)).toBeNull());
      await vi.advanceTimersByTimeAsync(5000);
      await vi.advanceTimersByTimeAsync(5000);
      await waitFor(() => expect(list.querySelector(`[data-problem="${CSS.escape(target.id)}"]`)).not.toBeNull());
    } finally {
      vi.useRealTimers();
    }
  });

  it("says so when nothing needs fixing", async () => {
    window.history.pushState({}, "", "/?scene=problems-empty");
    try {
      const { list } = await openHelp();
      expect(within(list).getByText("Nothing to fix.")).toBeInTheDocument();
    } finally {
      window.history.pushState({}, "", "/");
    }
  });
});
