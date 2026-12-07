import type { FirstRunStep } from "../../bindings/FirstRunStep";

/**
 * The FirstRunStep ordinals Rust stores (`Step::BY_ORDINAL`): hello 0 to starts_tonight 7, profile 8, steam_library 11. 9 and 10
 * are held for the phone's steps (src-tauri/README.md "First run"). `steps.test.ts` holds this to Rust's table.
 */
export const STEP_ORDER: readonly (FirstRunStep | null)[] = ["hello", "stores", "sources", "evenings", "lighting", "reveal", "first_three", "starts_tonight", "profile", null, null, "steam_library"];

/** Every step with an ordinal, in ordinal order. */
export const STORED_STEPS: readonly FirstRunStep[] = STEP_ORDER.filter((s): s is FirstRunStep => s !== null);

/** The order the screens come in: Profile and the desktop Steam library step follow Hello although their stored ordinals are the last ones. */
const FLOW: readonly FirstRunStep[] = ["hello", "profile", "steam_library", "stores", "sources", "evenings", "lighting", "reveal", "first_three", "starts_tonight"];

export const ordinalOf = (step: FirstRunStep): number => STEP_ORDER.indexOf(step);

const rankOf = (step: FirstRunStep): number => FLOW.indexOf(step);

/** Where a stored ordinal lands among the steps the person's view actually has: the first at or after it, else the last. The old Sources screen (2) is part of Stores now. A held ordinal (9, 10) starts over at Hello. */
export function resumeStep(ordinal: number, steps: readonly FirstRunStep[]): FirstRunStep {
  const known = STEP_ORDER[ordinal];
  const saved: FirstRunStep = known ?? (ordinal < STEP_ORDER.length ? "hello" : "starts_tonight");
  const at = rankOf(saved === "sources" ? "stores" : saved);
  const found = steps.find((s) => rankOf(s) >= at);
  return found ?? steps[steps.length - 1] ?? "hello";
}

/** The steps that exist only for some libraries, so a reloaded view can take the current one away. */
export const CASE_STEPS: readonly FirstRunStep[] = ["lighting", "reveal", "first_three", "starts_tonight"];

/** The step before or after `step` in the flow, so it works from a step the list no longer has. */
export function neighbour(steps: readonly FirstRunStep[], step: FirstRunStep, by: 1 | -1): FirstRunStep | null {
  const at = rankOf(step);
  if (by === 1) return steps.find((s) => rankOf(s) > at) ?? null;
  return [...steps].reverse().find((s) => rankOf(s) < at) ?? null;
}
