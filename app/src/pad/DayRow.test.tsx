import { fireEvent, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import type { DayChoice } from "../bindings/DayChoice";
import { DayRow } from "./DayRow";
import { FinishByChips } from "./FinishByChips";
import { mountPad } from "./padHarness";
import type { DateChip } from "../bindings/DateChip";
import type { WeekPick } from "../bindings/WeekPick";
import { addDays } from "./dates";

const TODAY = "2026-10-17";
const DAYS: DayChoice[] = Array.from({ length: 14 }, (_, i) => ({ date: addDays(TODAY, -i), label: i === 0 ? "Today" : `Day ${i}` }));

const MONDAY_WEEKS: WeekPick[] = ["2026-10-05", "2026-09-28", "2026-09-21"].map((value) => ({ value, label: `Week of ${Number(value.slice(8))} ${value.startsWith("2026-10") ? "Oct" : "Sep"}` }));
const SUNDAY_WEEKS: WeekPick[] = [{ value: "2026-10-04", label: "Week of 4 Oct" }];

function Row({ onChange, weeks = MONDAY_WEEKS }: { onChange?: (d: string) => void; weeks?: WeekPick[] }) {
  const [day, setDay] = useState(TODAY);
  return (
    <DayRow
      days={DAYS}
      weeks={weeks}
      value={day}
      onChange={(d) => {
        setDay(d);
        onChange?.(d);
      }}
    />
  );
}

describe("DayRow", () => {
  it("shows the last seven days and Earlier, with today chosen", () => {
    mountPad(<Row />);
    const chips = within(screen.getByRole("radiogroup", { name: "Day" })).getAllByRole("radio");
    expect(chips).toHaveLength(8);
    expect(chips[0]).toHaveTextContent("TodaySat 17");
    expect(chips[0]).toHaveAttribute("aria-checked", "true");
    expect(chips[1]).toHaveTextContent("Fri16 Oct");
    expect(chips[6]).toHaveTextContent("Sun11 Oct");
    expect(chips[7]).toHaveTextContent("Earlier");
    expect(chips[7]).toHaveAttribute("aria-checked", "false");
  });

  it("moves along the row with left and right and picks with A", () => {
    const onChange = vi.fn();
    const { press } = mountPad(<Row onChange={onChange} />);
    const chips = screen.getAllByRole("radio");
    chips[0]!.focus();
    press("right");
    press("right");
    expect(chips[2]).toHaveFocus();
    press("left");
    expect(chips[1]).toHaveFocus();
    press("a");
    expect(onChange).toHaveBeenCalledWith("2026-10-16");
    expect(chips[1]).toHaveAttribute("aria-checked", "true");
    press("left");
    press("left");
    expect(chips[0]).toHaveFocus();
  });

  it("Earlier opens a week list, then that week's days, and the chosen day shows on the chip", () => {
    const onChange = vi.fn();
    const { press } = mountPad(<Row onChange={onChange} />);
    const earlier = screen.getByRole("radio", { name: /Earlier/ });
    earlier.focus();
    fireEvent.click(earlier);
    const weeks = within(screen.getByRole("listbox", { name: "Earlier" })).getAllByRole("option");
    expect(weeks[0]).toHaveTextContent("Week of 5 Oct");
    expect(weeks).toHaveLength(3);
    press("a");
    const days = within(screen.getByRole("listbox", { name: "Week of 5 Oct" })).getAllByRole("option");
    expect(days.map((d) => d.textContent)).toEqual(["Sat 10 Oct", "Fri 9 Oct", "Thu 8 Oct", "Wed 7 Oct", "Tue 6 Oct", "Mon 5 Oct"]);
    press("down");
    press("a");
    expect(onChange).toHaveBeenCalledWith("2026-10-09");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("radio", { name: /Earlier/ })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("radio", { name: /Earlier/ })).toHaveTextContent("9 Oct");
    expect(screen.getByRole("radio", { name: /Earlier/ })).toHaveFocus();
  });

  it("B closes the week list without a change", () => {
    const onChange = vi.fn();
    const { press } = mountPad(<Row onChange={onChange} />);
    const earlier = screen.getByRole("radio", { name: /Earlier/ });
    earlier.focus();
    fireEvent.click(earlier);
    press("b");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });
});

describe("DayRow weeks", () => {
  it("lists the weeks the view gives, so a Sunday-first week opens on its Sunday", () => {
    const { press } = mountPad(<Row weeks={SUNDAY_WEEKS} />);
    const earlier = screen.getByRole("radio", { name: /Earlier/ });
    earlier.focus();
    fireEvent.click(earlier);
    press("a");
    const days = within(screen.getByRole("listbox", { name: "Week of 4 Oct" })).getAllByRole("option");
    expect(days.map((d) => d.textContent)).toEqual(["Sat 10 Oct", "Fri 9 Oct", "Thu 8 Oct", "Wed 7 Oct", "Tue 6 Oct", "Mon 5 Oct", "Sun 4 Oct"]);
  });
});

const CHIPS: DateChip[] = [
  { key: "week", label: "This week", date: "2026-10-18" },
  { key: "next", label: "Next week", date: "2026-10-25" },
  { key: "two", label: "In 2 weeks", date: "2026-11-01" },
  { key: "month", label: "In a month", date: "2026-11-17" },
];
const WEEK_PICKS: WeekPick[] = ["2026-10-18", "2026-10-25", "2026-11-01"].map((value, i) => ({ value, label: i === 2 ? "Week of 26 Oct · ends Sun 1 Nov" : `Week ${i}` }));

describe("FinishByChips", () => {
  const chips = (value: string | null, onPick = vi.fn()) => {
    const view = mountPad(<FinishByChips chips={CHIPS} weeks={WEEK_PICKS} value={value} onPick={onPick} />);
    return { ...view, onPick };
  };

  it("offers this week, next week, in 2 weeks, in a month and Pick a week", () => {
    chips("2026-10-25");
    const all = within(screen.getByRole("radiogroup", { name: "Finish by" })).getAllByRole("radio");
    expect(all.map((c) => c.textContent)).toEqual(["This week18 Oct", "Next week25 Oct", "In 2 weeks1 Nov", "In a month17 Nov", "Pick a week…"]);
    expect(all[1]).toHaveAttribute("aria-checked", "true");
  });

  it("A on a chip picks its date", () => {
    const { press, onPick } = chips(null);
    screen.getByRole("radio", { name: /Next week/ }).focus();
    press("a");
    expect(onPick).toHaveBeenCalledWith("2026-10-25");
  });

  it("Pick a week opens the week list and a pick sends the Sunday it ends on", () => {
    const { press, onPick } = chips(null);
    const more = screen.getByRole("radio", { name: /Pick a week/ });
    more.focus();
    fireEvent.click(more);
    const rows = within(screen.getByRole("listbox", { name: "Finish by" })).getAllByRole("option");
    expect(rows).toHaveLength(3);
    expect(rows[2]).toHaveTextContent("Week of 26 Oct");
    press("down");
    press("down");
    press("a");
    expect(onPick).toHaveBeenCalledWith("2026-11-01");
  });

  it("a date that is not on a chip marks Pick a week and shows the date", () => {
    chips("2026-12-20");
    const more = screen.getByRole("radio", { name: /Pick a week/ });
    expect(more).toHaveAttribute("aria-checked", "true");
    expect(more).toHaveTextContent("20 Dec");
  });
});
