import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunStep } from "../../bindings/FirstRunStep";

export function Dots({ copy, step }: { copy: FirstRunCopy; step: FirstRunStep }) {
  const dots = copy.dots.find((d) => d.step === step)?.dots ?? [];
  return (
    <div className="fr-dots" aria-hidden="true">
      {dots.map((d, i) => (
        <span key={i} data-dot={d} />
      ))}
    </div>
  );
}
