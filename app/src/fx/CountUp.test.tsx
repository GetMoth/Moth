import { act, render } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { CountUp } from "./CountUp";

afterEach(() => vi.restoreAllMocks());

it("never shows a number below where it starts when the first frame's time is earlier than the start", () => {
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => frames.push(cb));
  vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {});
  vi.spyOn(performance, "now").mockReturnValue(1000);
  const { container } = render(<CountUp to={2116} dur={1400} />);
  const el = container.querySelector("span")!;
  const shown: string[] = [el.textContent ?? ""];
  for (const t of [990, 984, 1000, 1700, 2400]) {
    const cb = frames.shift();
    if (cb) act(() => cb(t));
    shown.push(el.textContent ?? "");
  }
  expect(shown.every((s) => Number(s) >= 0)).toBe(true);
  expect(shown.slice(0, 4)).toEqual(["0", "0", "0", "0"]);
  expect(shown.at(-1)).toBe("2116");
});
