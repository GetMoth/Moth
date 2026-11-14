import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { WeekChart } from "../../bindings/WeekChart";
import { WeekBars } from "./WeekBars";

const day = (label: string, fraction: number, best = false) => ({ label, tip: `${label}: 1 h`, hours_label: "1 h", size_px: 40, fraction, weekend: false, best });

describe("Your week bars", () => {
  it("hands each bar its height as a fraction of the best day and marks the best day", () => {
    const chart = { key: "k", note: "n", foot: "f", circles: [day("Mon", 0.5), day("Tue", 1, true)] } as unknown as WeekChart;
    const { container } = render(<WeekBars chart={chart} />);
    const bars = [...container.querySelectorAll<HTMLElement>(".yr-wk-bar")];
    expect(bars.map((b) => b.style.getPropertyValue("--f"))).toEqual(["0.5", "1"]);
    expect(container.querySelector('[data-best="true"]')).toHaveTextContent("Tue");
    expect(container.querySelectorAll(".yr-wk > [title]")).toHaveLength(2);
  });
});
