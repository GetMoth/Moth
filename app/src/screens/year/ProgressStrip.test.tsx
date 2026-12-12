import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { DayLog } from "../../bindings/DayLog";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import type { ProgressGroup } from "../../bindings/ProgressGroup";
import type { ProgressStrip as Strip } from "../../bindings/ProgressStrip";
import type { ProgressUnit } from "../../bindings/ProgressUnit";
import { ProgressStrip } from "./ProgressStrip";

const unit = (i: number, now = false): ProgressUnit => ({ label: `Wk ${i}`, short: String(i), hours_label: `${i}h`, fraction: i / 40, top: { appid: "1", name: "Hades" }, now, best: false, aria: `Week ${i}, ${i}h, mostly Hades`, date: null });

function strip(n: number, kind: Strip["kind"] = "weeks"): Strip {
  const groups: ProgressGroup[] = [];
  for (let i = 1; i <= n; i++) {
    const g = Math.ceil(i / 4);
    if (!groups[g - 1]) groups.push({ label: `M${g}`, hours_label: "1h", month: g, pickable: true, selected: false, now: false, top: { appid: "1", name: "Hades" }, top_hours_label: "1h", units: [] });
    groups[g - 1]!.units.push(unit(i, i === n));
  }
  return { kind, progress: 0.3, step_label: `Week ${n} of 52`, stats: [{ value: "700h", label: "on pace" }], list_title: "Each month’s top game", groups, same_top: null, zoom: n === 1 ? { spans: [], ticks: [], bars: [{ label: "Thu 1", fraction: 1, now: true }] } : null, calendar: null };
}

describe("ProgressStrip", () => {
  it("one unit is a card that zooms into its days", () => {
    const { container } = render(<ProgressStrip strip={strip(1)} onPick={() => {}} />);
    expect(container.querySelector(".yp")).toHaveAttribute("data-mode", "solo");
    expect(screen.getByRole("group", { name: /^Week 1/ })).toHaveTextContent("Hades");
    expect(screen.getByText("Thu 1")).toBeInTheDocument();
    expect(screen.getByText("Week 1 of 52")).toBeInTheDocument();
  });

  it("up to twelve units carry a value, a name and a cover each, with no top-game list", () => {
    const { container } = render(<ProgressStrip strip={strip(12)} onPick={() => {}} />);
    expect(container.querySelector(".yp")).toHaveAttribute("data-mode", "label");
    expect(container.querySelectorAll(".yp-col-cover")).toHaveLength(12);
    expect(screen.getByText("Wk 7")).toBeInTheDocument();
    expect(screen.queryByText("Each month’s top game")).toBeNull();
  });

  it("more units turn compact, list each group's top game, and a group opens its chapter", () => {
    const onPick = vi.fn();
    const { container } = render(<ProgressStrip strip={strip(20)} onPick={onPick} />);
    expect(container.querySelector(".yp")).toHaveAttribute("data-mode", "mid");
    expect(screen.getByText("Each month’s top game")).toBeInTheDocument();
    expect(container.querySelectorAll(".yp-val")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "M2, 1h" }));
    expect(onPick).toHaveBeenCalledWith(2, undefined);
  });

  it("shows a column's value on tap or arrow keys, and a tap still opens a pickable group", () => {
    const onPick = vi.fn();
    render(<ProgressStrip strip={strip(20)} onPick={onPick} />);
    const columns = screen.getAllByRole("img", { name: /^Week/ });
    expect(columns.filter((c) => c.tabIndex === 0)).toEqual([columns[19]]);
    fireEvent.click(columns[2]!);
    expect(screen.getByRole("status")).toHaveTextContent("Week 3, 3h, mostly Hades");
    expect(onPick).toHaveBeenCalledWith(1, undefined);
    columns[2]!.focus();
    fireEvent.keyDown(columns[2]!, { key: "ArrowRight" });
    expect(columns[3]).toHaveFocus();
    expect(screen.getByRole("status")).toHaveTextContent("Week 4,");
  });

  it("keeps the tab stop on the last focused column and leaves the arrows alone at either end", () => {
    render(<ProgressStrip strip={strip(20)} onPick={() => {}} />);
    const columns = screen.getAllByRole("img", { name: /^Week/ });
    act(() => columns[4]!.focus());
    expect(columns.filter((c) => c.tabIndex === 0)).toEqual([columns[4]]);
    expect(fireEvent.keyDown(columns[4]!, { key: "ArrowRight" })).toBe(false);
    expect(columns.filter((c) => c.tabIndex === 0)).toEqual([columns[5]]);
    act(() => columns[0]!.focus());
    expect(fireEvent.keyDown(columns[0]!, { key: "ArrowLeft" })).toBe(true);
    act(() => columns[19]!.focus());
    expect(fireEvent.keyDown(columns[19]!, { key: "ArrowRight" })).toBe(true);
  });

  it("one game that topped every group replaces the list with a single line", () => {
    const same = { cover: { appid: "1", name: "Hades" }, line: "Hades topped all 5 months", hours_label: "40h" };
    render(<ProgressStrip strip={{ ...strip(20), same_top: same }} onPick={() => {}} />);
    expect(screen.getByText("Hades topped all 5 months")).toBeInTheDocument();
    expect(screen.queryByText("Each month’s top game")).toBeNull();
  });

  it("each day dot is a button, one Tab stop, moved through with the arrow keys", () => {
    const days = strip(6, "days");
    const units = days.groups.flatMap((g) => g.units);
    units.forEach((u, i) => {
      u.date = `2026-09-0${i + 1}`;
      u.now = false;
    });
    render(<ProgressStrip strip={days} onPick={() => {}} />);
    const dots = [...document.querySelectorAll<HTMLButtonElement>("button[data-day]")];
    expect(dots).toHaveLength(6);
    expect(dots.filter((d) => d.tabIndex === 0).map((d) => d.dataset.day)).toEqual(["2026-09-06"]);
    dots[5]!.focus();
    fireEvent.keyDown(dots[5]!, { key: "ArrowLeft" });
    expect(document.activeElement).toBe(dots[4]);
    fireEvent.keyDown(dots[4]!, { key: "Home" });
    expect(document.activeElement).toBe(dots[0]);
    expect(dots[0]!.tabIndex).toBe(0);
    fireEvent.keyDown(dots[0]!, { key: "End" });
    expect(document.activeElement).toBe(dots[5]);
    expect(screen.queryByText("Select a day to see its sessions.")).toBeNull();
  });

  it("weeks and months stay pictures, not buttons", () => {
    render(<ProgressStrip strip={strip(20)} onPick={() => {}} />);
    expect(document.querySelectorAll("button[data-day]")).toHaveLength(0);
  });

  it("a day opens its sessions in a sheet", async () => {
    const days = strip(3, "days");
    days.groups[0]!.units.forEach((u, i) => (u.date = `2026-09-0${i + 1}`));
    const log: DayLog = { date: "2026-09-02", label: "Wed 2 Sep", total_label: "0h", items: [] };
    const getDaySessions = vi.fn(() => Promise.resolve(log));
    const api: MothApi = { ...fixtureApi(), getDaySessions };
    render(
      <ApiContext.Provider value={api}>
        <ToastContext.Provider value={vi.fn()}>
          <ShellProvider initialScreen="year" captureKeys={false}>
            <ProgressStrip strip={days} onPick={() => {}} />
          </ShellProvider>
        </ToastContext.Provider>
      </ApiContext.Provider>,
    );
    await userEvent.click(document.querySelector<HTMLButtonElement>('button[data-day="2026-09-02"]')!);
    expect(await screen.findByText("No play on this day.")).toBeInTheDocument();
    expect(getDaySessions).toHaveBeenCalledWith("2026-09-02");
    expect(screen.getByRole("button", { name: "Log missed play" })).toBeInTheDocument();
  });

  describe("on a phone", () => {
    afterEach(() => vi.unstubAllGlobals());

    it("the day strip is one button that opens a month calendar; a day with play is marked and opens its sessions", async () => {
      vi.stubGlobal("matchMedia", (q: string) => ({ matches: q === "(max-width: 559px)", addEventListener: () => {}, removeEventListener: () => {} }));
      const days = strip(3, "days");
      days.calendar = { title: "September", weekdays: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"], lead: 1 };
      days.groups[0]!.units.forEach((u, i) => {
        u.date = `2026-09-0${i + 1}`;
        u.short = String(i + 1);
        u.fraction = i === 1 ? 0 : 0.5;
      });
      const getDaySessions = vi.fn(() => Promise.resolve({ date: "2026-09-03", label: "Thu 3 Sep", total_label: "0h", items: [] } as DayLog));
      render(
        <ApiContext.Provider value={{ ...fixtureApi(), getDaySessions }}>
          <ToastContext.Provider value={vi.fn()}>
            <ShellProvider initialScreen="year" captureKeys={false}>
              <ProgressStrip strip={days} onPick={() => {}} />
            </ShellProvider>
          </ToastContext.Provider>
        </ApiContext.Provider>,
      );
      expect(document.querySelectorAll("button[data-day]")).toHaveLength(0);
      await userEvent.click(screen.getByRole("button", { name: "Days" }));
      const picker = screen.getByRole("dialog", { name: "September" });
      expect(picker.querySelector<HTMLElement>(".yp-cal-lead")?.style.gridColumn).toBe("span 1");
      const buttons = [...picker.querySelectorAll<HTMLButtonElement>(".yp-day")];
      expect(buttons.map((b) => [b.querySelector("b")?.textContent, b.dataset.played])).toEqual([["1", "true"], ["2", "false"], ["3", "true"]]);
      expect(buttons[1]).not.toHaveTextContent("2h");
      await userEvent.click(buttons[2]!);
      expect(screen.queryByRole("dialog", { name: "September" })).toBeNull();
      expect(await screen.findByText("No play on this day.")).toBeInTheDocument();
      expect(getDaySessions).toHaveBeenCalledWith("2026-09-03");
    });
  });
});
