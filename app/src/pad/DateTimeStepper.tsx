import { dateOf, dayNumber, isoFromDayNumber, longDay, clockLabel, minutesOfDay, withDate, withMinutes } from "./dates";
import { NumberStepper } from "./NumberStepper";
import { t } from "../i18n/t";

const STEP = 15;
const LAST = 24 * 60 - STEP;

/** A date and a time of day, each stepped with a minus and plus: a pad's stand-in for a `datetime-local` field. */
export function DateTimeStepper({ label, value, onChange }: { label: string; value: string; onChange: (next: string) => void }) {
  return (
    <div className="pad-datetime" role="group" aria-label={label}>
      <NumberStepper label={t("{} day", label)} value={dayNumber(dateOf(value))} min={0} max={dayNumber("2999-12-31")} step={1} format={(n) => longDay(isoFromDayNumber(n))} onChange={(n) => onChange(withDate(value, isoFromDayNumber(n)))} />
      <NumberStepper label={t("{}: time", label)} value={minutesOfDay(value)} min={0} max={LAST} step={STEP} format={clockLabel} onChange={(n) => onChange(withMinutes(value, n))} />
    </div>
  );
}
