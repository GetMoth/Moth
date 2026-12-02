import { useEffect, useRef, useState, type PointerEvent, type ReactNode, type Ref } from "react";
import { Icon } from "../components/Icon";
import "../styles/tv-pickers.css";
import { StepHold } from "./stepHold";
import { useLineNav } from "./useLineNav";
import { t } from "../i18n/t";

export type NumberStepperProps = {
  value: number;
  onChange: (next: number) => void;
  min: number;
  max: number;
  step: number;
  /** Names what is being stepped: "Less minutes" on the minus button. */
  label: string;
  format?: (value: number) => string;
  /** The plus button, so a dialog can start focus there. */
  plusRef?: Ref<HTMLButtonElement>;
  note?: ReactNode;
};

/**
 * A minus, the value and a plus (frame 1n): the pad replacement for a number or time field. A press steps; a held pointer repeats
 * and goes four times faster after a few repeats (a held A never repeats on the pad, so each A is one step). The buttons stay
 * focusable at the bounds so focus never drops out from under the person.
 */
export function NumberStepper({ value, onChange, min, max, step, label, format = String, plusRef, note }: NumberStepperProps) {
  const root = useRef<HTMLDivElement>(null);
  const [hold] = useState(() => new StepHold());
  useLineNav(root, "x");

  useEffect(() => {
    let now = value;
    hold.use((dir, factor) => {
      const next = Math.min(max, Math.max(min, now + dir * step * factor));
      if (next === now) return;
      now = next;
      onChange(next);
    });
  }, [hold, value, min, max, step, onChange]);
  useEffect(() => () => hold.stop(), [hold]);

  const press = (dir: 1 | -1) => ({
    onPointerDown: (e: PointerEvent) => e.button === 0 && hold.press(dir),
    onPointerUp: () => hold.release(),
    onPointerCancel: () => hold.cancel(),
    onPointerLeave: () => hold.cancel(),
    onClick: () => hold.click(dir),
  });

  return (
    <div ref={root} className="pad-stepper-wrap">
      <div className="pad-stepper" role="group" aria-label={label}>
        <button type="button" className="pad-stepper-btn" data-line-item="" aria-label={t("Less {}", label)} aria-disabled={value <= min} {...press(-1)}>
          <Icon name="minus" />
        </button>
        <output className="pad-stepper-value" aria-live="polite">
          {format(value)}
        </output>
        <button ref={plusRef} type="button" className="pad-stepper-btn" data-line-item="" aria-label={t("More {}", label)} aria-disabled={value >= max} {...press(1)}>
          <Icon name="plus" />
        </button>
      </div>
      {note && <span className="pad-stepper-note">{note}</span>}
    </div>
  );
}
