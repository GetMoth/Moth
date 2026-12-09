import type { CardLengths } from "../../bindings/CardLengths";
import type { Length } from "../../bindings/Length";
import type { TimeBasis } from "../../bindings/TimeBasis";

/** The bar's marks use `full` where the choice says `complete`. */
export const MARK_OF: Record<string, string> = { main: "main", extras: "extras", complete: "full" };

/** The length the estimate really counts (`used`, after a missing time falls back), as the chip names it: "32h main story". */
export function chosenLength(lengths: CardLengths): { key: string; hours: string; name: string } | null {
  const o = lengths.choice.options.find((x) => x.key === lengths.choice.used) ?? lengths.choice.options[0];
  return o ? { key: o.key, hours: o.hours_label ?? "–", name: o.label.toLowerCase() } : null;
}

/** The Time left chip's basis, built from the choice so it always names the hours and the length that counts: "45h main + extras · HowLongToBeat". */
export function chipBasis(lengths: CardLengths): TimeBasis | null {
  const chosen = chosenLength(lengths);
  if (!chosen) return null;
  const kind = lengths.choice.enabled ? "hltb" : /IGDB/.test(lengths.source) ? "igdb" : "person";
  const source = lengths.choice.enabled ? "HowLongToBeat" : lengths.source.replace(/\.$/, "");
  const length_label = `${chosen.hours} ${chosen.name}`;
  return { hours: Number.parseFloat(chosen.hours) || 0, length: chosen.key as Length, kind, label: `${length_label} · ${source}`, length_label, source };
}
