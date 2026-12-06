import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunStep } from "../../bindings/FirstRunStep";
import { Lamp } from "./Lamp";
import { useLamp } from "./lampContext";

const OWN_PROGRESS: readonly FirstRunStep[] = ["hello", "profile", "steam_library", "stores", "sources", "lighting", "reveal"];

export function Dots({ copy, step }: { copy: FirstRunCopy; step: FirstRunStep }) {
  const row = copy.dots.find((d) => d.step === step);
  const { lamp, busy, retry } = useLamp();
  return (
    <div className="fr-top">
      <div className="fr-dots-row">
        <div className="fr-dots" aria-hidden="true">
          {(row?.dots ?? []).map((d, i) => (
            <span key={i} data-dot={d} />
          ))}
        </div>
        {row && <span className="fr-step-of">{row.label}</span>}
      </div>
      {lamp && !OWN_PROGRESS.includes(step) && <Lamp lamp={lamp} busy={busy} onRetry={retry} />}
    </div>
  );
}
