import { useSyncExternalStore } from "react";

/** Whether a media query matches; false where the browser has no matchMedia. */
export function useMedia(query: string): boolean {
  const subscribe = (notify: () => void) => {
    const list = typeof window.matchMedia === "function" ? window.matchMedia(query) : null;
    list?.addEventListener("change", notify);
    return () => list?.removeEventListener("change", notify);
  };
  const read = () => (typeof window.matchMedia === "function" ? window.matchMedia(query).matches : false);
  return useSyncExternalStore(subscribe, read, () => false);
}
