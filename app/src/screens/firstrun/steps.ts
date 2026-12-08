import type { FirstRunPhoneResume } from "../../bindings/FirstRunPhoneResume";
import type { FirstRunStep } from "../../bindings/FirstRunStep";

/**
 * The FirstRunStep ordinals Rust stores (`Step::BY_ORDINAL`): hello 0 to starts_tonight 7, then profile 8, the phone's sync 9
 * and phone_games 10, and the desktop's steam_library 11, each added last so saved runs keep their screens. `steps.test.ts`
 * holds this to Rust's table.
 */
export const STEP_ORDER: readonly FirstRunStep[] = ["hello", "stores", "sources", "evenings", "lighting", "reveal", "first_three", "starts_tonight", "profile", "sync", "phone_games", "steam_library"];

/** The order the desktop screens come in: Profile and the Steam library step follow Hello although their stored ordinals are the last ones. */
const FLOW: readonly FirstRunStep[] = ["hello", "profile", "steam_library", "stores", "sources", "evenings", "lighting", "reveal", "first_three", "starts_tonight"];

/** The phone's run (`FirstRunView.phone_steps`) is in its own order: Profile comes last. */
const isPhoneRun = (steps: readonly FirstRunStep[]): boolean => steps.includes("sync");

export const ordinalOf = (step: FirstRunStep): number => STEP_ORDER.indexOf(step);

const rankOf = (step: FirstRunStep, steps: readonly FirstRunStep[]): number => (isPhoneRun(steps) ? steps : FLOW).indexOf(step);

/**
 * Where a stored ordinal lands among the steps the person's view actually has. On the phone Rust's `phone_resume` table says
 * (an older seven-step phone run moves forward). Otherwise: the first at or after it, else the last; the old Sources screen (2)
 * is part of Stores now, and a phone's own steps start a desktop over at Hello.
 */
export function resumeStep(ordinal: number, steps: readonly FirstRunStep[], phoneResume?: readonly FirstRunPhoneResume[]): FirstRunStep {
  const saved: FirstRunStep = STEP_ORDER[ordinal] ?? "starts_tonight";
  if (isPhoneRun(steps)) {
    const to = phoneResume?.find((r) => r.from === saved)?.to ?? saved;
    return steps.includes(to) ? to : (steps[0] ?? "sync");
  }
  const desktop: FirstRunStep = saved === "sources" ? "stores" : PHONE_ONLY.includes(saved) ? "hello" : saved;
  const at = rankOf(desktop, steps);
  const found = steps.find((s) => rankOf(s, steps) >= at);
  return found ?? steps[steps.length - 1] ?? "hello";
}

/** The steps only the phone's run has: a window that widens out of the phone layout moves on from them. */
export const PHONE_ONLY: readonly FirstRunStep[] = ["sync", "phone_games"];

/** The steps that exist only for some libraries, so a reloaded view can take the current one away. */
export const CASE_STEPS: readonly FirstRunStep[] = ["lighting", "reveal", "first_three", "starts_tonight"];

/** The step before or after `step` in the flow, so it works from a step the list no longer has. */
export function neighbour(steps: readonly FirstRunStep[], step: FirstRunStep, by: 1 | -1): FirstRunStep | null {
  const at = rankOf(step, steps);
  if (by === 1) return steps.find((s) => rankOf(s, steps) > at) ?? null;
  return [...steps].reverse().find((s) => rankOf(s, steps) < at) ?? null;
}
