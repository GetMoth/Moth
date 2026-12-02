import { useEffect, useState } from "react";
import { padKeys } from "../pad/padActions";
import { browserPadSource, type PadSource } from "../pad/padSource";
import type { PadSnapshot } from "../pad/padState";

/** How often to look for a controller press while the desktop layout is up. */
export const POLL_MS = 250;
/** After the switch, pointer events are the layout moving under a still mouse, not a person reaching for it. */
export const SETTLE_MS = 600;
const STICK = 0.6;
/** Pointer travel that counts as a person using the mouse. */
const MOUSE_PX = 24;

function standardPads(pads: ReadonlyArray<PadSnapshot>): ReadonlyArray<PadSnapshot> {
  return pads.filter((p) => p.mapping === "standard");
}

/** A button down or a stick pushed well past its dead zone on any pad. */
export function padTouched(pads: ReadonlyArray<PadSnapshot>): boolean {
  return standardPads(pads).some((p) => Array.from(p.buttons).some((b) => b.pressed) || Array.from(p.axes).some((a) => Math.abs(a) > STICK));
}

/**
 * Whether a controller is the thing being used right now, for Display mode "auto" on a computer: a press switches to the
 * TV layout, and the mouse, a typed key or the pad going away switches back. Off (always false) when `enabled` is false.
 */
export function useAutoPad(enabled: boolean, source: PadSource = browserPadSource): boolean {
  const [on, setOn] = useState(false);

  useEffect(() => {
    if (!enabled) return;
    if (on) return;
    // A press only counts while Moth has the focus, so the poll runs only then: in the tray or behind a game it would wake
    // the web process four times a second for nothing (Pass seven).
    let id = 0;
    const sync = () => {
      const look = document.hasFocus() && !document.hidden;
      if (look && !id) {
        id = window.setInterval(() => {
          if (padTouched(source.read())) setOn(true);
        }, POLL_MS);
      } else if (!look && id) {
        window.clearInterval(id);
        id = 0;
      }
    };
    sync();
    window.addEventListener("focus", sync);
    window.addEventListener("blur", sync);
    document.addEventListener("visibilitychange", sync);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("focus", sync);
      window.removeEventListener("blur", sync);
      document.removeEventListener("visibilitychange", sync);
    };
  }, [enabled, on, source]);

  useEffect(() => {
    if (!enabled || !on) return;
    const since = performance.now();
    let travel = 0;
    const settled = () => performance.now() - since > SETTLE_MS;
    const off = () => setOn(false);
    const onMove = (e: PointerEvent) => {
      if (!settled()) return;
      travel += Math.abs(e.movementX) + Math.abs(e.movementY);
      if (travel > MOUSE_PX) off();
    };
    const onDown = () => settled() && off();
    const onKey = (e: KeyboardEvent) => {
      if (settled() && !padKeys.has(e)) off();
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("keydown", onKey, true);
    const gone = window.setInterval(() => {
      if (standardPads(source.read()).length === 0) off();
    }, POLL_MS * 4);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
      window.clearInterval(gone);
    };
  }, [enabled, on, source]);

  return enabled && on;
}
