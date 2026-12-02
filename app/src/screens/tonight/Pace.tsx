import { useEffect, useId, useRef, type CSSProperties } from "react";
import type { PlanView } from "../../bindings/PlanView";
import { t } from "../../i18n/t";
import { KEY_STEPS, STEPS, midOf, paceAt, paceFrom } from "./paceScale";
import type { PacePreview } from "./usePacePreview";

export function PaceSlider({ plan, pace }: { plan: PlanView; pace: PacePreview }) {
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const range = { min: plan.min_hours, max: plan.max_hours };
  const mid = midOf(range);
  const at = paceAt(pace.hours, range);
  const live = useRef({ range, pace });
  useEffect(() => {
    live.current = { range, pace };
  });
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    const done = () => live.current.pace.commit(paceFrom(Number(el.value) / STEPS, live.current.range));
    el.addEventListener("change", done);
    return () => el.removeEventListener("change", done);
  }, []);
  const marks = [
    { key: "recent", hours: plan.recent_hours, text: (h: string) => t("Last 4 weeks · {}", h) },
    { key: "goals", hours: plan.on_time_hours, text: (h: string) => t("Every goal on time · {}", h) },
  ].flatMap((m) => (m.hours === null ? [] : [{ ...m, hours: m.hours }]));
  return (
    <div className="tn-pace">
      <div className="tn-pace-top">
        <label htmlFor={id}>{t("Hours a week")}</label>
        <output htmlFor={id} className="tn-pace-value">
          {t("{}h", pace.hours)}
        </output>
      </div>
      <div className="tn-pace-track">
        <input
          ref={input}
          id={id}
          type="range"
          min={0}
          max={STEPS}
          step={1}
          value={Math.round(at * STEPS)}
          aria-valuetext={t("{}h", pace.hours)}
          style={{ "--fill": `${(at * 100).toFixed(2)}%` } as CSSProperties}
          onChange={(e) => pace.drag(paceFrom(Number(e.target.value) / STEPS, range))}
          onKeyDown={(e) => {
            const by = KEY_STEPS[e.key];
            if (!by) return;
            e.preventDefault();
            pace.drag(Math.max(range.min, Math.min(range.max, pace.hours + by)));
          }}
          onKeyUp={(e) => {
            if (KEY_STEPS[e.key]) pace.commit(pace.hours);
          }}
        />
        {marks.map((m) => (
          <span key={m.key} className="tn-pace-tick" data-kind={m.key} aria-hidden="true" style={{ "--at": paceAt(m.hours, range).toFixed(4) } as CSSProperties} />
        ))}
      </div>
      <div className="tn-pace-ends" aria-hidden="true">
        <span>{t("{}h", range.min)}</span>
        {mid !== null && <span className="tn-pace-mid">{t("{}h", mid)}</span>}
        <span>{t("{}h", range.max)}</span>
      </div>
      {marks.length > 0 && (
        <div className="tn-pace-marks">
          {marks.map((m) => (
            <button key={m.key} type="button" className="tn-pace-mark" data-kind={m.key} aria-pressed={pace.hours === m.hours} onClick={() => pace.commit(m.hours)}>
              {m.text(t("{}h", m.hours))}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
