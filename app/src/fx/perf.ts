import { useSyncExternalStore } from "react";

export type PerfTier = "full" | "balanced" | "lite";

/** Share of the designed point/spark count each tier keeps; `data-motion="reduce"` is decided first, elsewhere. */
export const TIER_BURST: Record<PerfTier, number> = { full: 1, balanced: 0.6, lite: 0.3 };
export const TIER_POINTS: Record<PerfTier, number> = { full: 1, balanced: 0.5, lite: 0.5 };

export function perfTier(): PerfTier {
  if (typeof document === "undefined") return "full";
  const v = document.documentElement.dataset.perf;
  return v === "balanced" || v === "lite" ? v : "full";
}

function subscribe(notify: () => void): () => void {
  const mo = new MutationObserver(notify);
  mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-perf"] });
  return () => mo.disconnect();
}

/** `data-power="battery"` (see battery.ts): the moth swarm canvases draw nothing or one still frame; CSS glows do not read it. */
export function powerSaving(): boolean {
  return typeof document !== "undefined" && document.documentElement.dataset.power === "battery";
}

function subscribePower(notify: () => void): () => void {
  const mo = new MutationObserver(notify);
  mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-power"] });
  return () => mo.disconnect();
}

export function usePowerSaving(): boolean {
  return useSyncExternalStore(subscribePower, powerSaving, () => false);
}

export function usePerfTier(): PerfTier {
  return useSyncExternalStore(subscribe, perfTier, () => "full");
}
