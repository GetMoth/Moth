import { afterEach, describe, expect, it, vi } from "vitest";
import { CLIPBOARD_CLEAR_MS, clearIfHolding } from "./clipboardClear";

function clip(read: () => Promise<string>) {
  const writeText = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, "clipboard", { value: { readText: read, writeText }, configurable: true });
  return writeText;
}

afterEach(() => vi.useRealTimers());

describe("clearIfHolding", () => {
  it("clears when the clipboard still holds the code", async () => {
    const w = clip(() => Promise.resolve("ABC"));
    await clearIfHolding("ABC");
    expect(w).toHaveBeenCalledWith("");
  });

  it("leaves something else the person copied since", async () => {
    const w = clip(() => Promise.resolve("other"));
    await clearIfHolding("ABC");
    expect(w).not.toHaveBeenCalled();
  });

  it("overwrites with an empty string when the clipboard cannot be read", async () => {
    const w = clip(() => Promise.reject(new Error("denied")));
    await clearIfHolding("ABC");
    expect(w).toHaveBeenCalledWith("");
  });

  it("runs after 30 s on a timer", async () => {
    vi.useFakeTimers();
    const w = clip(() => Promise.resolve("ABC"));
    setTimeout(() => void clearIfHolding("ABC"), CLIPBOARD_CLEAR_MS);
    await vi.advanceTimersByTimeAsync(CLIPBOARD_CLEAR_MS - 1);
    expect(w).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(w).toHaveBeenCalledWith("");
  });
});
