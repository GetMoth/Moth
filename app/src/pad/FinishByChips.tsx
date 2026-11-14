import { useRef, useState } from "react";
import type { DateChip } from "../bindings/DateChip";
import type { WeekPick } from "../bindings/WeekPick";
import { cx } from "../components/cx";
import "../styles/tv-pickers.css";
import { dayMonth } from "./dates";
import { ListChoice } from "./ListChoice";
import { useLineNav } from "./useLineNav";
import { t } from "../i18n/t";

export type FinishByChipsProps = {
  /** `PlanSection.finish_by_chips` */
  chips: ReadonlyArray<DateChip>;
  /** `PlanSection.week_choices` */
  weeks: ReadonlyArray<WeekPick>;
  value: string | null;
  onPick: (date: string) => void;
  /** One more chip after "Pick a week…": "Before a release…". */
  extra?: { label: string; date: string | null; on: boolean; onPick: () => void };
};

/** "Finish by" on a pad (frame 1b): week chips instead of a date field, and "Pick a week…" for anything further out. */
export function FinishByChips({ chips, weeks, value, onPick, extra }: FinishByChipsProps) {
  const root = useRef<HTMLDivElement>(null);
  const [picking, setPicking] = useState(false);
  useLineNav(root, "x");
  const onChip = chips.some((c) => c.date === value);
  return (
    <div ref={root} className="pad-days pad-finish" role="radiogroup" aria-label={t("Finish by")}>
      {chips.map((c) => (
        <button key={c.key} type="button" role="radio" aria-checked={c.date === value} data-line-item="" className="pad-day" onClick={() => onPick(c.date)}>
          <span className="pad-day-top">{c.label}</span>
          <span className="pad-day-sub">{dayMonth(c.date)}</span>
        </button>
      ))}
      <button type="button" role="radio" aria-checked={!!value && !onChip} data-line-item="" className={cx("pad-day", "pad-day-earlier")} onClick={() => setPicking(true)}>
        <span className="pad-day-top">{t("Pick a week…")}</span>
        {value && !onChip && <span className="pad-day-sub">{dayMonth(value)}</span>}
      </button>
      {extra && (
        <button type="button" role="radio" aria-checked={extra.on} data-line-item="" className={cx("pad-day", "pad-day-earlier")} onClick={extra.onPick}>
          <span className="pad-day-top">{extra.label}</span>
          {extra.date && <span className="pad-day-sub">{extra.date}</span>}
        </button>
      )}
      {picking && <ListChoice title={t("Finish by")} kicker={t("Pick a week")} options={weeks} value={value ?? ""} onPick={onPick} onClose={() => setPicking(false)} />}
    </div>
  );
}
