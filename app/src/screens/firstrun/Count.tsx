import { useCallback } from "react";
import { CountUp } from "../../fx";
import type { FirstRunCounter } from "../../bindings/FirstRunCounter";
import { withCommas } from "./fieldLayout";

/** A number that counts up and, while an import is still arriving, carries on from where it was. */
export function Count({ to, suffix = "" }: { to: number; suffix?: string }) {
  const format = useCallback((n: number) => `${withCommas(n)}${suffix}`, [suffix]);
  return <CountUp to={to} live format={format} dur={1400} />;
}

/** One counter line from Rust, already cut into its number, unit and words: the number counts, the words stay. */
export function CounterLine({ counter: c }: { counter: FirstRunCounter }) {
  return (
    <div className="fr-counter" role="group" aria-label={c.text}>
      <span className="fr-counter-n" aria-hidden="true">
        {c.count === null ? null : <Count to={c.count} suffix={c.unit} />}
      </span>
      <span className="fr-counter-l" aria-hidden="true">
        {c.label}
      </span>
    </div>
  );
}
