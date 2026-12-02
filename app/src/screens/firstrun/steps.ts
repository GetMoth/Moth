import type { FirstRunStep } from "../../bindings/FirstRunStep";

/** The FirstRunStep ordinals Rust stores (hello 0 to starts_tonight 7). */
export const STEP_ORDER: readonly FirstRunStep[] = ["hello", "stores", "sources", "evenings", "lighting", "reveal", "first_three", "starts_tonight"];

export const ordinalOf = (step: FirstRunStep): number => STEP_ORDER.indexOf(step);

/** Where a stored ordinal lands among the steps the person's view actually has: the first at or after it, else the last. The old Sources screen (2) is part of Stores now. */
export function resumeStep(ordinal: number, steps: readonly FirstRunStep[]): FirstRunStep {
  const at = ordinal === ordinalOf("sources") ? ordinalOf("stores") : ordinal;
  const found = steps.find((s) => ordinalOf(s) >= at);
  return found ?? steps[steps.length - 1] ?? "hello";
}

/** The steps that exist only for some libraries, so a reloaded view can take the current one away. */
export const CASE_STEPS: readonly FirstRunStep[] = ["lighting", "reveal", "first_three", "starts_tonight"];

/** The step before or after `step` by ordinal, so it works from a step the list no longer has. */
export function neighbour(steps: readonly FirstRunStep[], step: FirstRunStep, by: 1 | -1): FirstRunStep | null {
  const at = ordinalOf(step);
  if (by === 1) return steps.find((s) => ordinalOf(s) > at) ?? null;
  return [...steps].reverse().find((s) => ordinalOf(s) < at) ?? null;
}
