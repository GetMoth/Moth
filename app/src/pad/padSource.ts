import type { PadSnapshot } from "./padState";

/**
 * Where gamepad readings come from. The webview's Gamepad API is the only source today; a Rust event source (gilrs) can
 * replace it by implementing this and being passed to `PadProvider`.
 */
export interface PadSource {
  /** Every connected pad right now. The loop only calls this while Moth has the window focus. */
  read(): PadSnapshot[];
  /** Calls back with how many pads are connected whenever that changes. Returns the stop function. */
  watch(onCount: (count: number) => void): () => void;
}

function snapshot(g: Gamepad): PadSnapshot {
  return { index: g.index, id: g.id, mapping: g.mapping, buttons: g.buttons, axes: g.axes };
}

export const browserPadSource: PadSource = {
  read: () => (typeof navigator.getGamepads === "function" ? Array.from(navigator.getGamepads()).filter((g): g is Gamepad => !!g && g.connected).map(snapshot) : []),
  watch(onCount) {
    const connected = new Set<number>();
    const add = (e: Event) => {
      connected.add((e as GamepadEvent).gamepad.index);
      onCount(connected.size);
    };
    const drop = (e: Event) => {
      connected.delete((e as GamepadEvent).gamepad.index);
      onCount(connected.size);
    };
    window.addEventListener("gamepadconnected", add);
    window.addEventListener("gamepaddisconnected", drop);
    return () => {
      window.removeEventListener("gamepadconnected", add);
      window.removeEventListener("gamepaddisconnected", drop);
    };
  },
};
