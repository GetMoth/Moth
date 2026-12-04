import { useCallback } from "react";
import { CountUp } from "../../fx";
import type { FirstRunCounter } from "../../bindings/FirstRunCounter";
import { grouped } from "./fieldLayout";

/** A number that counts up and, while an import is still arriving, carries on from where it was; it lands on Rust's own `number`. */
export function Count({ to, number, separator, suffix = "" }: { to: number; number: string; separator: string; suffix?: string }) {
  const format = useCallback((n: number) => `${n === to ? number : grouped(n, separator)}${suffix}`, [to, number, separator, suffix]);
  return <CountUp to={to} live format={format} dur={1400} />;
}

/** One counter line from Rust, already cut into its number, unit and words: the number counts, the words stay. */
export function CounterLine({ counter: c }: { counter: FirstRunCounter }) {
  return (
    <div className="fr-counter" role="group" aria-label={c.text}>
      <span className="fr-counter-n" aria-hidden="true" data-final={c.count === null ? undefined : `${c.number}${c.unit}`}>
        {c.count === null ? null : <Count to={c.count} number={c.number} separator={c.separator} suffix={c.unit} />}
      </span>
      <span className="fr-counter-l" aria-hidden="true">
        {c.label}
      </span>
    </div>
  );
}
