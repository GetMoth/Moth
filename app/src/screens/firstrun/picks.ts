import type { FirstRunCandidate } from "../../bindings/FirstRunCandidate";

/**
 * The index of the next option for one slot that no other slot is showing, wrapping round; the same game can be an alternate
 * in two slots, and a game is never picked twice.
 */
export function nextOption(options: readonly FirstRunCandidate[], at: number, taken: ReadonlySet<string>): number {
  for (let k = 1; k < options.length; k++) {
    const i = (at + k) % options.length;
    if (!taken.has(options[i]?.appid ?? "")) return i;
  }
  return at;
}
