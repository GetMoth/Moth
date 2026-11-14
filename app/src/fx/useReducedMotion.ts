import { useSyncExternalStore } from "react";

const QUERY = "(prefers-reduced-motion: reduce)";

export function prefersReducedMotion(): boolean {
  if (typeof document === "undefined") return false;
  const root = document.documentElement;
  if (root.dataset.motion === "reduce") return true;
  return typeof matchMedia === "function" && matchMedia(QUERY).matches;
}

function subscribe(notify: () => void): () => void {
  const mq = typeof matchMedia === "function" ? matchMedia(QUERY) : null;
  mq?.addEventListener("change", notify);
  const mo = new MutationObserver(notify);
  mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-motion"] });
  return () => {
    mq?.removeEventListener("change", notify);
    mo.disconnect();
  };
}

export function useReducedMotion(): boolean {
  return useSyncExternalStore(subscribe, prefersReducedMotion, () => false);
}
