import { useCallback, useEffect, useRef } from "react";
import type { PointerEvent } from "react";

const HOLD_MS = 450;
const SLOP = 10;

/** Touch long-press that starts selecting; the click that follows the hold is swallowed so the cover does not also open. */
export function useLongPress(onHold: () => void) {
  const timer = useRef<number | undefined>(undefined);
  const origin = useRef<{ x: number; y: number } | null>(null);
  const held = useRef(false);
  const release = useRef<number | undefined>(undefined);
  const cancel = useCallback(() => {
    window.clearTimeout(timer.current);
    origin.current = null;
  }, []);
  const lift = useCallback(() => {
    cancel();
    if (!held.current) return;
    window.clearTimeout(release.current);
    release.current = window.setTimeout(() => {
      held.current = false;
    }, 400);
  }, [cancel]);
  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
      window.clearTimeout(release.current);
    },
    [],
  );
  const onPointerDown = useCallback(
    (e: PointerEvent) => {
      if (e.pointerType === "mouse") return;
      held.current = false;
      origin.current = { x: e.clientX, y: e.clientY };
      timer.current = window.setTimeout(() => {
        held.current = true;
        origin.current = null;
        onHold();
      }, HOLD_MS);
    },
    [onHold],
  );
  const onPointerMove = useCallback(
    (e: PointerEvent) => {
      const o = origin.current;
      if (o && Math.hypot(e.clientX - o.x, e.clientY - o.y) > SLOP) cancel();
    },
    [cancel],
  );
  const swallowClick = useCallback((e: { stopPropagation: () => void; preventDefault: () => void }) => {
    if (!held.current) return false;
    held.current = false;
    e.stopPropagation();
    e.preventDefault();
    return true;
  }, []);
  return {
    handlers: { onPointerDown, onPointerMove, onPointerUp: lift, onPointerCancel: lift, onContextMenu: (e: { preventDefault: () => void }) => held.current && e.preventDefault() },
    swallowClick,
  };
}
