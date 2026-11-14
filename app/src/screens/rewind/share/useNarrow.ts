import { useSyncExternalStore } from "react";

function subscribe(notify: () => void) {
  window.addEventListener("resize", notify);
  return () => window.removeEventListener("resize", notify);
}

export function useNarrow(px: number): boolean {
  return useSyncExternalStore(
    subscribe,
    () => window.innerWidth < px,
    () => false,
  );
}
