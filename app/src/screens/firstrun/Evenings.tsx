import { useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../../api";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunEvenings } from "../../bindings/FirstRunEvenings";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { SegmentedControl } from "../../components/SegmentedControl";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";
import { CounterLine } from "./Count";
import { CoverField } from "./CoverField";
import { arrange } from "./fieldLayout";
import { Dots } from "./parts";
import { useFocusOnEnter } from "./useLocalProfile";
import type { Evenings as Answer } from "./useFirstRun";

export type EveningsProps = { copy: FirstRunCopy; view: FirstRunView; value: Answer; onChange: (next: Answer) => void; onBack: () => void; onNext: () => void; onSkip: (answer: Answer) => void };

const FIELD_COVERS = 48;
const HOURS_RANGE = { min: 2, max: 80 };

/**
 * Frame 1c. The number is the person's rough weekly play, not a goal. Rust owns the arithmetic: every step asks for the
 * screen at the new hours (the worked example and whether the buttons can go further), and nothing is saved until Continue
 * or Skip, which uses the default Rust names.
 */
export function Evenings({ copy, view, value, onChange, onBack, onNext, onSkip }: EveningsProps) {
  const api = useApi();
  const toast = useToast();
  const [shown, setShown] = useState<FirstRunEvenings>(view.evenings);
  const issued = useRef(0);
  const primary = useFocusOnEnter<HTMLButtonElement>();

  useEffect(() => {
    const id = ++issued.current;
    api.getFirstRunEvenings(value.hours, value.weekStart).then(
      (e) => id === issued.current && setShown(e),
      (err: unknown) => id === issued.current && toast(messageOf(err)),
    );
  }, [api, toast, value.hours, value.weekStart]);

  const e = shown;
  const covers = useMemo(() => arrange(view.lighting?.covers ?? []).slice(0, FIELD_COVERS), [view.lighting]);
  const step = (by: 1 | -1) => onChange({ ...value, hours: Math.min(HOURS_RANGE.max, Math.max(HOURS_RANGE.min, value.hours + by)) });

  return (
    <>
      <div className="fr-col">
        <Dots copy={copy} step="evenings" />
        <div className="fr-text fr-rise">
          <h2 className="fr-h2">{e.title}</h2>
          <p className="fr-body">{e.body}</p>
          <div className="fr-stepper" role="group" aria-label={e.stepper.label}>
            <Button variant="secondary" iconOnly icon="minus" className="fr-step" aria-label={t("Fewer hours")} disabled={!e.stepper.can_down} onClick={() => step(-1)} />
            <span className="fr-stepper-n" aria-live="polite" aria-label={e.stepper.label}>
              {e.stepper.value}
            </span>
            <Button variant="secondary" iconOnly icon="plus" className="fr-step" aria-label={t("More hours")} disabled={!e.stepper.can_up} onClick={() => step(1)} />
            <span className="fr-stepper-u" aria-hidden="true">
              {e.stepper.unit}
            </span>
          </div>
          <p className="fr-body fr-example">
            {e.example} {e.example_note}
          </p>
          <div className="fr-week">
            <span id="fr-week-label">{e.week_label}</span>
            <SegmentedControl label={e.week_label} value={value.weekStart} options={e.week} onChange={(weekStart) => onChange({ ...value, weekStart: weekStart === "sunday" ? "sunday" : "monday" })} />
          </div>
        </div>
        <div className="fr-actions">
          <Button variant="ghost" className="fr-quiet fr-back" onClick={onBack}>
            {view.stores.back_label}
          </Button>
          <span className="fr-actions-right">
            <Button variant="ghost" className="fr-quiet" onClick={() => onSkip({ hours: e.default_hours, weekStart: value.weekStart })}>
              {e.skip_label}
            </Button>
            <Button ref={primary} variant="primary" className="fr-primary fr-primary-sm" onClick={onNext}>
              {e.continue_label}
              <Icon name="arrow-right" />
            </Button>
          </span>
        </div>
      </div>
      <div className="fr-fieldside">
        <CoverField covers={covers} />
        {view.lighting && (
          <div className="fr-livecount fr-livecount-pair">
            {view.lighting.counters.slice(0, 2).map((c) => (
              <CounterLine key={c.text} counter={c} />
            ))}
          </div>
        )}
      </div>
    </>
  );
}
