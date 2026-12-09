import { useEffect, type RefObject } from "react";

export function useReturnFocus(open: boolean, anchor: RefObject<HTMLElement | null>, trigger: string, popup: string) {
  useEffect(() => {
    const box = anchor.current;
    if (!open || !box) return;
    return () => {
      const active = document.activeElement;
      if (active && active !== document.body && !box.querySelector(popup)?.contains(active)) return;
      box.querySelector<HTMLElement>(trigger)?.focus({ preventScroll: true });
    };
  }, [open, anchor, trigger, popup]);
}
