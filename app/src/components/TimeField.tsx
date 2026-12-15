import { useId, useRef, useState, type ChangeEvent, type KeyboardEvent } from "react";
import { uiLang, t } from "../i18n/t";
import { NumberStepper } from "../pad/NumberStepper";
import { clockLabel } from "../pad/dates";
import { useDisplay } from "../shell/display";
import { cx } from "./cx";

function uses12Hour(lang: string): boolean {
  return new Intl.DateTimeFormat(lang, { hour: "numeric" }).resolvedOptions().hourCycle?.startsWith("h1") ?? false;
}

function dayPeriod(pm: boolean, lang: string): string {
  const parts = new Intl.DateTimeFormat(lang, { hour: "numeric", hourCycle: "h12" }).formatToParts(new Date(2000, 0, 1, pm ? 15 : 9));
  return parts.find((p) => p.type === "dayPeriod")?.value ?? (pm ? "PM" : "AM");
}

const two = (n: number) => String(n).padStart(2, "0");

function parse(value: string): [number, number] {
  const [h, m] = value.split(":").map(Number);
  return [Number.isFinite(h) ? h! : 0, Number.isFinite(m) ? m! : 0];
}

type Part = "h" | "m";
const partOf = (el: HTMLInputElement): Part => (el.dataset.part === "m" ? "m" : "h");

export type TimeFieldProps = { label?: string; "aria-label"?: string; value: string; onChange: (next: string) => void; className?: string };

/** A time of day as hour and minute boxes, plus AM and PM buttons where the language uses them. Digits from the number row or the numpad change the time at once; a finished hour moves on to the minutes. */
export function TimeField({ label, value, onChange, className, ...rest }: TimeFieldProps) {
  const id = useId();
  const lang = uiLang();
  const twelve = uses12Hour(lang);
  const [h24, min] = parse(value);
  const pm = h24 >= 12;
  const shownHour = twelve ? ((h24 + 11) % 12) + 1 : h24;
  const [typing, setTyping] = useState<{ part: Part; text: string } | null>(null);
  const minRef = useRef<HTMLInputElement>(null);
  const hourRef = useRef<HTMLInputElement>(null);
  const { tv } = useDisplay();
  const name = label ?? rest["aria-label"] ?? t("Time");

  if (tv) return <NumberStepper label={name} value={h24 * 60 + min} min={0} max={24 * 60 - 15} step={15} format={clockLabel} onChange={(n) => onChange(clockLabel(n))} />;

  function emit(hour: number, minute: number) {
    onChange(`${two(hour)}:${two(minute)}`);
  }

  function typeDigit(part: Part, digit: number) {
    const fresh = typing?.part !== part || typing.text.length >= 2;
    const text = fresh ? String(digit) : typing.text + digit;
    const n = Number(text);
    if (part === "m") {
      const done = text.length === 2 || n > 5;
      emit(h24, Math.min(59, n));
      setTyping(done ? null : { part, text });
      return;
    }
    const max = twelve ? 12 : 23;
    const done = text.length === 2 || n * 10 > max;
    const hour = Math.min(max, n);
    if (twelve ? hour > 0 : true) emit(twelve ? (hour % 12) + (pm ? 12 : 0) : hour, min);
    setTyping(done ? null : { part, text });
    if (done) minRef.current?.focus();
  }

  function setHalf(toPm: boolean) {
    if (toPm !== pm) emit((h24 + 12) % 24, min);
  }

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const part = partOf(e.currentTarget);
    const atEnd = e.currentTarget.selectionStart === e.currentTarget.value.length;
    if (/^[0-9]$/.test(e.key)) {
      e.preventDefault();
      typeDigit(part, Number(e.key));
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      setTyping(null);
      const by = e.key === "ArrowUp" ? 1 : -1;
      if (part === "h") emit((h24 + by + 24) % 24, min);
      else emit(h24, (min + by * (e.shiftKey ? 15 : 1) + 60) % 60);
    } else if (twelve && /^[aApP]$/.test(e.key)) {
      e.preventDefault();
      setHalf(/[pP]/.test(e.key));
    } else if (part === "h" && (e.key === ":" || e.key === "." || (e.key === "ArrowRight" && atEnd))) {
      e.preventDefault();
      setTyping(null);
      minRef.current?.focus();
    } else if (part === "m" && e.key === "ArrowLeft" && e.currentTarget.selectionStart === 0) {
      e.preventDefault();
      setTyping(null);
      hourRef.current?.focus();
    } else if (e.key === "Backspace" || e.key === "Delete") {
      e.preventDefault();
      setTyping({ part, text: "" });
    }
  }

  function onInput(e: ChangeEvent<HTMLInputElement>) {
    const digits = e.target.value.replace(/\D/g, "");
    if (digits) typeDigit(partOf(e.target), Number(digits.at(-1)));
  }

  const shown = (part: Part) => (typing?.part === part ? typing.text : part === "h" ? (twelve ? String(shownHour) : two(shownHour)) : two(min));
  const box = { inputMode: "numeric" as const, autoComplete: "off", className: "tf-part", onKeyDown, onChange: onInput, onFocus: (e: { target: HTMLInputElement }) => e.target.select(), onBlur: () => setTyping(null) };

  return (
    <div className={cx("field m-field", className)}>
      {label && (
        <label htmlFor={`${id}-h`} id={`${id}-l`}>
          {label}
        </label>
      )}
      <div className="tf" role="group" aria-labelledby={label ? `${id}-l` : undefined} aria-label={label ? undefined : name}>
        <div className="input tf-box">
          <input {...box} id={`${id}-h`} ref={hourRef} data-part="h" aria-label={t("hours")} value={shown("h")} />
          <span className="tf-colon" aria-hidden="true">
            :
          </span>
          <input {...box} ref={minRef} data-part="m" aria-label={t("minutes")} value={shown("m")} />
        </div>
        {twelve && (
          <div className="tf-half" role="radiogroup" aria-label={name}>
            {[false, true].map((isPm) => (
              <button key={String(isPm)} type="button" role="radio" aria-checked={pm === isPm} className="tf-half-opt" onClick={() => setHalf(isPm)}>
                {dayPeriod(isPm, lang)}
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
