import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useNow } from "./useNow";

let hidden = false;

beforeEach(() => {
  vi.useFakeTimers();
  hidden = false;
  vi.spyOn(document, "hidden", "get").mockImplementation(() => hidden);
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const setHidden = (h: boolean) =>
  act(() => {
    hidden = h;
    document.dispatchEvent(new Event("visibilitychange"));
  });

describe("useNow", () => {
  it("ticks while shown, stands still while hidden and catches up when shown again", () => {
    const { result } = renderHook(() => useNow(true, 1000));
    const t0 = result.current;
    act(() => void vi.advanceTimersByTime(3000));
    expect(result.current - t0).toBe(3000);
    setHidden(true);
    const frozen = result.current;
    act(() => void vi.advanceTimersByTime(60_000));
    expect(result.current).toBe(frozen);
    expect(vi.getTimerCount()).toBe(0);
    setHidden(false);
    expect(result.current - frozen).toBe(60_000);
    act(() => void vi.advanceTimersByTime(1000));
    expect(result.current - frozen).toBe(61_000);
  });

  it("does not tick when inactive", () => {
    renderHook(() => useNow(false));
    expect(vi.getTimerCount()).toBe(0);
  });
});
