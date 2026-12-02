import { act, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PadSnapshot } from "../pad/padState";
import type { PadSource } from "../pad/padSource";
import { DisplayProvider } from "./DisplayProvider";
import { useDisplay } from "./display";
import { padTouched } from "./useAutoPad";

const DESKTOP_UA = "Mozilla/5.0 (X11; Linux x86_64) Chrome/130";

function pad(pressed: boolean, axis = 0): PadSnapshot {
  return { index: 0, id: "Pad", mapping: "standard", buttons: [{ pressed, touched: pressed, value: pressed ? 1 : 0 }] as unknown as readonly GamepadButton[], axes: [axis, 0] };
}

function fakeSource() {
  const state = { pads: [] as PadSnapshot[] };
  const source: PadSource = { read: () => state.pads, watch: () => () => {} };
  return { state, source };
}

function Probe() {
  return <span data-testid="tv">{useDisplay().tv ? "tv" : "desktop"}</span>;
}

function mount(mode: "auto" | "tv" | "desktop", source: PadSource) {
  return render(
    <DisplayProvider initialMode={mode} ua={DESKTOP_UA} search="" applyToDocument={false} deck={false} padSource={source}>
      <Probe />
    </DisplayProvider>,
  );
}

describe("controller on a computer", () => {
  beforeEach(() => {
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
  });

  it("counts a button or a pushed stick, not a resting pad", () => {
    expect(padTouched([pad(false)])).toBe(false);
    expect(padTouched([pad(false, 0.2)])).toBe(false);
    expect(padTouched([pad(true)])).toBe(true);
    expect(padTouched([pad(false, -0.9)])).toBe(true);
    expect(padTouched([])).toBe(false);
    expect(padTouched([{ ...pad(false, -1), mapping: "" }])).toBe(false);
  });

  it("reads the pads only while Moth has the focus, and starts again when it gets it back", () => {
    vi.useFakeTimers();
    try {
      const focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
      const { source } = fakeSource();
      const read = vi.spyOn(source, "read");
      const view = mount("auto", source);
      act(() => void vi.advanceTimersByTime(5000));
      expect(read).not.toHaveBeenCalled();
      focus.mockReturnValue(true);
      act(() => void window.dispatchEvent(new Event("focus")));
      act(() => void vi.advanceTimersByTime(1000));
      expect(read.mock.calls.length).toBeGreaterThanOrEqual(4);
      focus.mockReturnValue(false);
      act(() => void window.dispatchEvent(new Event("blur")));
      const seen = read.mock.calls.length;
      act(() => void vi.advanceTimersByTime(5000));
      expect(read.mock.calls.length).toBe(seen);
      view.unmount();
    } finally {
      vi.useRealTimers();
    }
  });

  it("auto mode goes to the TV layout on a press and back on the mouse", async () => {
    const { state, source } = fakeSource();
    const view = mount("auto", source);
    expect(view.getByTestId("tv").textContent).toBe("desktop");
    state.pads = [pad(true)];
    await waitFor(() => expect(view.getByTestId("tv").textContent).toBe("tv"), { timeout: 2000 });
    state.pads = [pad(false)];
    await new Promise((r) => setTimeout(r, 700));
    act(() => {
      window.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    });
    await waitFor(() => expect(view.getByTestId("tv").textContent).toBe("desktop"));
  });

  it("a typed key switches back but a key the pad layer sent does not", async () => {
    const { state, source } = fakeSource();
    const view = mount("auto", source);
    state.pads = [pad(true)];
    await waitFor(() => expect(view.getByTestId("tv").textContent).toBe("tv"), { timeout: 2000 });
    await new Promise((r) => setTimeout(r, 700));
    const { padKeys } = await import("../pad/padActions");
    const own = new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true });
    padKeys.add(own);
    act(() => {
      window.dispatchEvent(own);
    });
    expect(view.getByTestId("tv").textContent).toBe("tv");
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "a", bubbles: true }));
    });
    await waitFor(() => expect(view.getByTestId("tv").textContent).toBe("desktop"));
  });

  it("the pad being unplugged switches back", async () => {
    const { state, source } = fakeSource();
    const view = mount("auto", source);
    state.pads = [pad(true)];
    await waitFor(() => expect(view.getByTestId("tv").textContent).toBe("tv"), { timeout: 2000 });
    state.pads = [];
    await waitFor(() => expect(view.getByTestId("tv").textContent).toBe("desktop"), { timeout: 3000 });
  });

  it("a chosen Desktop or TV mode is never overridden", async () => {
    const { state, source } = fakeSource();
    state.pads = [pad(true)];
    const desktop = mount("desktop", source);
    await new Promise((r) => setTimeout(r, 600));
    expect(desktop.getByTestId("tv").textContent).toBe("desktop");
    desktop.unmount();
    state.pads = [];
    const tv = mount("tv", source);
    await new Promise((r) => setTimeout(r, 1200));
    expect(tv.getByTestId("tv").textContent).toBe("tv");
  });
});
