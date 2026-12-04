import { act, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CounterLine } from "./Count";
import { grouped } from "./fieldLayout";

afterEach(() => vi.useRealTimers());

describe("Lighting counters", () => {
  it("count up grouped the way Rust groups, so Hungarian 1250 is never written without its separator", () => {
    expect(grouped(1250, " ")).toBe("1 250");
    expect(grouped(18760, ".")).toBe("18.760");
    expect(grouped(999, ",")).toBe("999");
    expect(grouped(1234567, ",")).toBe("1,234,567");
  });

  it("lands on Rust's own number text with the unit, and the words stay apart", () => {
    vi.useFakeTimers();
    const { container } = render(
      <CounterLine counter={{ text: "1 250 óra játszva", count: 1250, number: "1 250", separator: " ", unit: " óra", label: "játszva" }} />,
    );
    act(() => void vi.advanceTimersByTime(2000));
    expect(container.querySelector(".fr-counter-n")?.textContent).toBe("1 250 óra");
    expect(container.querySelector(".fr-counter-l")?.textContent).toBe("játszva");
    expect(container.querySelector(".fr-counter")?.getAttribute("aria-label")).toBe("1 250 óra játszva");
  });
});
