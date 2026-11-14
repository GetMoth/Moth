import { useId } from "react";
import type { ChoiceProps } from "./choice";
import { cx } from "./cx";
import { useDisplay } from "../shell/display";
import { ChoiceSelect } from "./Input";
import { Icon } from "./Icon";

export type SegmentedOption<T extends string> = { value: T; label: string; icon?: string };

export type SegmentedControlProps<T extends string> = ChoiceProps<T> & {
  options: ReadonlyArray<SegmentedOption<T>>;
  className?: string;
  /** The D-pad passes over it (TV mode: LT and RT change it). */
  padSkip?: boolean;
  /** In TV mode the choice is one button that opens a short list (`ListChoice`) instead of a row of chips. */
  list?: boolean;
};

export function SegmentedControl<T extends string>({ options, value, onChange, label, className, padSkip, list }: SegmentedControlProps<T>) {
  const name = useId();
  const { tv } = useDisplay();
  if (tv && list) return <ChoiceSelect className="input" aria-label={label} title={label} value={value} options={options.map((o) => ({ value: o.value, label: o.label }))} onChange={(e) => onChange(e.target.value as T)} />;
  return (
    <div role="radiogroup" aria-label={label} className={cx("seg", className)} data-pad-skip={padSkip ? "" : undefined}>
      {options.map((o) => (
        <label key={o.value} className="seg-opt">
          <input type="radio" name={name} value={o.value} checked={o.value === value} onChange={() => onChange(o.value)} />
          {o.icon && <Icon name={o.icon} className="m-seg-opt-icon" />}
          <span>{o.label}</span>
        </label>
      ))}
    </div>
  );
}
