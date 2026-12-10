import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import data from "../../api/fixtures/prices/view.json";
import { PriceChart } from "./PriceChart";
import type { PriceItem } from "./pricesView";

const items = data.items as unknown as PriceItem[];

describe("PriceChart", () => {
  it("puts the lowest, current and regular price in its label", () => {
    const item = items.find((i) => i.history.length > 1)!;
    render(<PriceChart item={item} today={data.today} />);
    const label = screen.getByRole("img").getAttribute("aria-label")!;
    expect(label).toMatch(/^Price over the last year\. Lowest .+\. Now .+\. /);
    expect(label).toContain(item.regular_text);
  });
});
