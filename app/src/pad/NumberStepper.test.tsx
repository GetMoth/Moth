import { act, fireEvent, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NumberStepper } from "./NumberStepper";
import { mountPad } from "./padHarness";

function Host({ start = 90, min = 15, max = 180, onChange }: { start?: number; min?: number; max?: number; onChange?: (n: number) => void }) {
  const [v, setV] = useState(start);
  return (
    <NumberStepper
      label="minutes"
      value={v}
      min={min}
      max={max}
      step={15}
      onChange={(n) => {
        setV(n);
        onChange?.(n);
      }}
    />
  );
}

const plus = () => screen.getByRole("button", { name: "More minutes" });
const minus = () => screen.getByRole("button", { name: "Less minutes" });
const value = () => screen.getByRole("group", { name: "minutes" }).querySelector("output")!.textContent;

describe("NumberStepper", () => {
  it("steps by one step a press", () => {
    mountPad(<Host />);
    fireEvent.click(plus());
    expect(value()).toBe("105");
    fireEvent.click(minus());
    fireEvent.click(minus());
    expect(value()).toBe("75");
  });

  it("A on the focused plus steps once", () => {
    const { press } = mountPad(<Host />);
    plus().focus();
    press("a");
    expect(value()).toBe("105");
  });

  it("left and right move between minus and plus and stop at the ends", () => {
    const { press } = mountPad(<Host />);
    plus().focus();
    press("left");
    expect(minus()).toHaveFocus();
    press("left");
    expect(minus()).toHaveFocus();
    press("right");
    expect(plus()).toHaveFocus();
  });

  it("stops at the bounds, keeps focus on the button and marks it disabled", () => {
    const onChange = vi.fn();
    mountPad(<Host start={165} max={180} onChange={onChange} />);
    plus().focus();
    fireEvent.click(plus());
    expect(value()).toBe("180");
    expect(plus()).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(plus());
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(plus()).toHaveFocus();
    expect(minus()).toHaveAttribute("aria-disabled", "false");
  });

  it("never goes below the minimum", () => {
    mountPad(<Host start={30} min={15} />);
    fireEvent.click(minus());
    fireEvent.click(minus());
    expect(value()).toBe("15");
  });

  describe("holding a pointer", () => {
    beforeEach(() => void vi.useFakeTimers());
    afterEach(() => void vi.useRealTimers());

    it("steps once at once, repeats after a delay, then goes four times faster", () => {
      mountPad(<Host start={15} max={100000} />);
      fireEvent.pointerDown(plus(), { button: 0 });
      expect(value()).toBe("30");
      act(() => void vi.advanceTimersByTime(399));
      expect(value()).toBe("30");
      act(() => void vi.advanceTimersByTime(1 + 110 * 6));
      expect(value()).toBe(String(30 + 15 * 6));
      act(() => void vi.advanceTimersByTime(110));
      expect(value()).toBe(String(30 + 15 * 6 + 60));
      fireEvent.pointerUp(plus());
      const after = value();
      act(() => void vi.advanceTimersByTime(1000));
      expect(value()).toBe(after);
    });

    it("a mouse click is one step, not two", () => {
      mountPad(<Host />);
      fireEvent.pointerDown(plus(), { button: 0 });
      fireEvent.pointerUp(plus());
      fireEvent.click(plus());
      expect(value()).toBe("105");
      fireEvent.click(plus());
      expect(value()).toBe("120");
    });
  });
});
