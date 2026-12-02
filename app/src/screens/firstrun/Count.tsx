import { useCallback } from "react";
import { CountUp } from "../../fx";
import { parseCounter, withCommas } from "./fieldLayout";

/** A number that counts up and, while an import is still arriving, carries on from where it was. */
export function Count({ to, suffix = "" }: { to: number; suffix?: string }) {
  const format = useCallback((n: number) => `${withCommas(n)}${suffix}`, [suffix]);
  return <CountUp to={to} live format={format} dur={1400} />;
}

/** One counter line from Rust ("4,363h played, from your stores, before Moth"): the number counts, the words stay. */
export function CounterLine({ text }: { text: string }) {
  const c = parseCounter(text);
  return (
    <div className="fr-counter" role="group" aria-label={text}>
      <span className="fr-counter-n" aria-hidden="true">
        {c.to === null ? null : <Count to={c.to} suffix={c.suffix} />}
      </span>
      <span className="fr-counter-l" aria-hidden="true">
        {c.label}
      </span>
    </div>
  );
}
