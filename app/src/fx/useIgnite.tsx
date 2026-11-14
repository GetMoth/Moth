import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { IgniteFlash } from "./IgniteFlash";
import { prefersReducedMotion } from "./useReducedMotion";

const pointer = { x: 0, y: 0 };
let tracking = false;

function trackPointer() {
  if (tracking || typeof window === "undefined") return;
  tracking = true;
  window.addEventListener(
    "pointerdown",
    (e) => {
      pointer.x = e.clientX;
      pointer.y = e.clientY;
    },
    { capture: true, passive: true },
  );
}

/** `ignite()` mounts the flash at the last pointer-down for 1.7s; nothing mounts under reduced motion. */
export function useIgnite(): { flash: ReactNode; ignite: () => void } {
  const [shown, setShown] = useState<{ id: number; x: number; y: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    trackPointer();
    return () => clearTimeout(timer.current);
  }, []);

  const ignite = useCallback(() => {
    if (prefersReducedMotion()) return;
    clearTimeout(timer.current);
    setShown({ id: Date.now(), x: pointer.x, y: pointer.y });
    timer.current = setTimeout(() => setShown(null), 1700);
  }, []);

  return { flash: shown && <IgniteFlash key={shown.id} x={shown.x} y={shown.y} />, ignite };
}
