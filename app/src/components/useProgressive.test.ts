import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useProgressive } from "./useProgressive";

function manual() {
  const queue: Array<() => void> = [];
  return { schedule: (cb: () => void) => (queue.push(cb), () => void queue.splice(queue.indexOf(cb), 1)), flush: () => queue.shift()?.(), size: () => queue.length };
}

const range = (n: number) => Array.from({ length: n }, (_, i) => i);

describe("useProgressive", () => {
  it("shows the first chunk at once and the rest one chunk per idle slice", () => {
    const idle = manual();
    const items = range(100);
    const { result } = renderHook(() => useProgressive(items, 10, 30, idle.schedule));
    expect(result.current).toHaveLength(10);
    act(() => idle.flush());
    expect(result.current).toHaveLength(40);
    act(() => idle.flush());
    act(() => idle.flush());
    expect(result.current).toHaveLength(100);
    expect(idle.size()).toBe(0);
  });

  it("returns a short list whole without scheduling anything", () => {
    const idle = manual();
    const items = range(5);
    const { result } = renderHook(() => useProgressive(items, 10, 30, idle.schedule));
    expect(result.current).toBe(items);
    expect(idle.size()).toBe(0);
  });

  it("keeps what is mounted when the list narrows a little, and starts over when it shrinks below the first chunk", () => {
    const idle = manual();
    let items = range(100);
    const { result, rerender } = renderHook(() => useProgressive(items, 10, 90, idle.schedule));
    act(() => idle.flush());
    expect(result.current).toHaveLength(100);
    items = range(60);
    rerender();
    expect(result.current).toHaveLength(60);
    items = range(4);
    rerender();
    expect(result.current).toHaveLength(4);
    items = range(100);
    rerender();
    expect(result.current).toHaveLength(10);
  });

  it("cancels the pending slice when it unmounts", () => {
    const idle = manual();
    const items = range(100);
    const { unmount } = renderHook(() => useProgressive(items, 10, 30, idle.schedule));
    expect(idle.size()).toBe(1);
    unmount();
    expect(idle.size()).toBe(0);
  });
});
