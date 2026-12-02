import { describe, expect, it } from "vitest";
import type { NightSession } from "../../bindings/NightSession";
import { nightTrack, splitDate } from "./nightTimeline";
import { splitLabel } from "./partsUtil";

const s = (start: string, end: string): NightSession => ({ cover: { appid: start, name: start }, start, end, minutes: 0, hours_label: "" });

describe("nightTrack", () => {
  it("unwraps midnight and keeps sessions in order", () => {
    const t = nightTrack([s("22:00", "23:00"), s("23:30", "01:30")]);
    expect(t.bars[0]!.x).toBe(0);
    expect(t.bars[1]!.x + t.bars[1]!.w).toBeCloseTo(100);
    expect(t.lanes).toBe(1);
  });
  it("puts overlapping sessions in separate lanes", () => {
    const t = nightTrack([s("21:41", "01:08"), s("22:04", "01:04")]);
    expect(t.bars.map((b) => b.lane)).toEqual([0, 1]);
    expect(t.lanes).toBe(2);
  });
  it("ticks on whole hours, labelled around the clock", () => {
    expect(nightTrack([s("22:30", "01:30")]).ticks.map((x) => x.label)).toEqual(["23:00", "00:00", "01:00"]);
  });
  it("copes with nothing and with unreadable times", () => {
    expect(nightTrack([]).bars).toEqual([]);
    expect(nightTrack([s("soon", "later")]).bars).toEqual([]);
  });
});

describe("labels", () => {
  it("splits the weekday off a date", () => {
    expect(splitDate("Fri 19 Jun")).toEqual(["Fri", "19 Jun"]);
    expect(splitDate("19 Jun")).toEqual(["", "19 Jun"]);
  });
  it("splits a figure from its unit with its decimals", () => {
    expect(splitLabel("85.3h")).toEqual({ value: 85.3, decimals: 1, unit: "h" });
    expect(splitLabel("1,204h")).toEqual({ value: 1204, decimals: 0, unit: "h" });
    expect(splitLabel("Estimating")).toBeNull();
  });
});
