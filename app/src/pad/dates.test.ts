import { describe, expect, it } from "vitest";
import { addDays, dayNumber, isoFromDayNumber, minutesOfDay, withDate, withMinutes, earlierDays, clockLabel, localToday, longDay, minutesLabel } from "./dates";

describe("dates", () => {
  it("adds days across a month and a year", () => {
    expect(addDays("2026-10-30", 3)).toBe("2026-11-02");
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
    expect(addDays("2026-03-01", -1)).toBe("2026-02-28");
  });

  it("names days", () => {
    expect(longDay("2026-10-17")).toBe("Sat 17 Oct");
    expect(localToday(new Date(2026, 9, 7, 23, 30))).toBe("2026-10-07");
  });

  it("writes minutes and clock times", () => {
    expect(minutesLabel(45)).toBe("45m");
    expect(minutesLabel(90)).toBe("1h 30m");
    expect(minutesLabel(120)).toBe("2h");
    expect(clockLabel(605)).toBe("10:05");
  });

  it("lists only the days of a week the row does not show", () => {
    expect(earlierDays("2026-10-05", "2026-10-17")).toEqual(["2026-10-10", "2026-10-09", "2026-10-08", "2026-10-07", "2026-10-06", "2026-10-05"]);
    expect(earlierDays("2026-09-28", "2026-10-17")).toHaveLength(7);
    expect(earlierDays("2026-10-04", "2026-10-17")).toEqual(["2026-10-10", "2026-10-09", "2026-10-08", "2026-10-07", "2026-10-06", "2026-10-05", "2026-10-04"]);
  });

  it("converts dates to day numbers and back across daylight saving", () => {
    expect(isoFromDayNumber(dayNumber("2026-03-29") + 1)).toBe("2026-03-30");
    expect(isoFromDayNumber(dayNumber("2026-10-25") - 1)).toBe("2026-10-24");
    expect(dayNumber("1970-01-02")).toBe(1);
  });

  it("swaps the date or the time of a datetime-local value", () => {
    expect(minutesOfDay("2026-10-17T20:14")).toBe(1214);
    expect(withDate("2026-10-17T20:14", "2026-10-16")).toBe("2026-10-16T20:14");
    expect(withMinutes("2026-10-17T20:14", 75)).toBe("2026-10-17T01:15");
  });
});
