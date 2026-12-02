import { useRef, useState } from "react";
import type { DayChoice } from "../bindings/DayChoice";
import type { WeekPick } from "../bindings/WeekPick";
import { cx } from "../components/cx";
import "../styles/tv-pickers.css";
import { dayMonth, earlierDays, longDay, weekdayDay, weekdayOf } from "./dates";
import { ListChoice } from "./ListChoice";
import { useLineNav } from "./useLineNav";
import { t } from "../i18n/t";

export type DayRowProps = {
  /** Newest first, today first: `LogSessionView.days`. */
  days: ReadonlyArray<DayChoice>;
  /** The weeks "Earlier…" lists, newest first, each valued by the day it starts on: `LogSessionView.earlier_weeks`. */
  weeks: ReadonlyArray<WeekPick>;
  value: string;
  onChange: (date: string) => void;
  label?: string;
};

const SHOWN = 7;
type Open = "weeks" | { week: string } | null;

/**
 * The last seven days as chips (frame 1n) plus "Earlier…", which opens a list of weeks and then that week's days. Left and right
 * move along the row, A picks. It replaces a date picker, which a pad cannot drive.
 */
export function DayRow({ days, weeks, value, onChange, label: given }: DayRowProps) {
  const label = given ?? t("Day");
  const root = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState<Open>(null);
  useLineNav(root, "x");
  const recent = days.slice(0, SHOWN);
  const today = days[0]?.date ?? value;
  const inRow = recent.some((d) => d.date === value);

  return (
    <div ref={root} className="pad-days" role="radiogroup" aria-label={label}>
      {recent.map((d, i) => (
        <button key={d.date} type="button" role="radio" aria-checked={d.date === value} data-line-item="" className="pad-day" onClick={() => onChange(d.date)}>
          <span className="pad-day-top">{i === 0 ? "Today" : weekdayOf(d.date)}</span>
          <span className="pad-day-sub">{i === 0 ? weekdayDay(d.date) : dayMonth(d.date)}</span>
        </button>
      ))}
      <button type="button" role="radio" aria-checked={!inRow} data-line-item="" className={cx("pad-day", "pad-day-earlier")} onClick={() => setOpen("weeks")}>
        <span className="pad-day-top">{t("Earlier")}</span>
        <span className="pad-day-sub">{inRow ? "…" : dayMonth(value)}</span>
      </button>
      {open === "weeks" && (
        <ListChoice
          title={t("Earlier")}
          kicker={label}
          options={weeks}
          value=""
          onPick={(start) => setOpen({ week: start })}
          onClose={() => setOpen((o) => (o === "weeks" ? null : o))}
        />
      )}
      {open !== null && open !== "weeks" && (
        <ListChoice
          title={t("Week of {}", dayMonth(open.week))}
          kicker={label}
          options={earlierDays(open.week, today).map((d) => ({ value: d, label: longDay(d) }))}
          value={value}
          onPick={onChange}
          onClose={() => setOpen(null)}
        />
      )}
    </div>
  );
}
