import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { WeekChart } from "../../bindings/WeekChart";
import { WeekCircles } from "./WeekCircles";

const circle = (label: string, size_px: number) => ({ label, tip: `${label}: 1 h`, hours_label: "1 h", size_px, weekend: false, best: false });

describe("Your week", () => {
  it("hands each circle its size as a variable so the row can scale it to the column", () => {
    const chart = { key: "k", note: "n", foot: "f", circles: [circle("Mon", 112), circle("Tue", 40)] } as unknown as WeekChart;
    const { container } = render(<WeekCircles chart={chart} />);
    const dots = [...container.querySelectorAll<HTMLElement>(".yr-dow-slot > span")];
    expect(dots.map((d) => d.style.getPropertyValue("--d"))).toEqual(["112", "40"]);
    expect((dots[0] as HTMLElement).style.width).toBe("");
  });
});
