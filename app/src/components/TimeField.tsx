import { useEffect, useId, useRef, useState, type CSSProperties, type ChangeEvent, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { Icon } from "./Icon";
import { uiLang, t } from "../i18n/t";
import { NumberStepper } from "../pad/NumberStepper";
import { clockLabel } from "../pad/dates";
import { useDisplay } from "../shell/display";
import { cx } from "./cx";
import { SegmentedControl } from "./SegmentedControl";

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
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState<CSSProperties | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const popRef = useRef<HTMLDivElement>(null);
  const { tv } = useDisplay();
  useEffect(() => {
    if (!open || !place) return;
    popRef.current?.querySelectorAll<HTMLElement>(".tf-opt[aria-selected='true']").forEach((el) => {
      const col = el.parentElement!;
      col.scrollTop = el.offsetTop - col.offsetTop - (col.clientHeight - el.offsetHeight) / 2;
    });
    const away = (e: PointerEvent) => !rootRef.current?.contains(e.target as Node) && !popRef.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: globalThis.KeyboardEvent) => e.key === "Escape" && (e.stopImmediatePropagation(), setOpen(false));
    const shut = () => setOpen(false);
    document.addEventListener("pointerdown", away);
    window.addEventListener("keydown", esc, true);
    addEventListener("resize", shut);
    return () => {
      document.removeEventListener("pointerdown", away);
      window.removeEventListener("keydown", esc, true);
      removeEventListener("resize", shut);
    };
  }, [open, place]);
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
    if ((e.nativeEvent as InputEvent).inputType?.startsWith("delete")) return setTyping({ part: partOf(e.target), text: "" });
    const digits = e.target.value.slice(0, e.target.selectionStart ?? undefined).replace(/\D/g, "");
    if (digits) typeDigit(partOf(e.target), Number(digits.at(-1)));
  }

  const hours = twelve ? [12, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] : Array.from({ length: 24 }, (_, i) => i);
  const minutes = [...new Set([...Array.from({ length: 12 }, (_, i) => i * 5), min])].sort((a, b) => a - b);
  const pickHour = (h: number) => emit(twelve ? (h % 12) + (pm ? 12 : 0) : h, min);
  function toggle() {
    if (open) return setOpen(false);
    const field = boxRef.current!.getBoundingClientRect();
    const row = rootRef.current!.getBoundingClientRect();
    const zoom = field.width / (boxRef.current!.offsetWidth || field.width) || 1;
    const tall = (innerWidth < 720 ? 222 : 192) * zoom;
    const down = innerHeight - field.bottom - 12 >= tall || field.top < innerHeight - field.bottom;
    setPlace({ left: row.left / zoom, width: row.width / zoom, ...(down ? { top: field.bottom / zoom + 6 } : { bottom: (innerHeight - field.top) / zoom + 6 }) });
    setOpen(true);
  }
  const pickMinute = (m: number) => (emit(h24, m), setOpen(false));

  const shown = (part: Part) => (typing?.part === part ? typing.text : part === "h" ? (twelve ? String(shownHour) : two(shownHour)) : two(min));
  const box = { inputMode: "numeric" as const, autoComplete: "off", className: "tf-part", onKeyDown, onChange: onInput, onBlur: () => setTyping(null) };

  return (
    <div className={cx("field m-field", className)}>
      {label && (
        <label htmlFor={`${id}-h`} id={`${id}-l`}>
          {label}
        </label>
      )}
      <div ref={rootRef} className="tf" role="group" aria-labelledby={label ? `${id}-l` : undefined} aria-label={label ? undefined : name}>
        <div ref={boxRef} className="input tf-box" dir="ltr" onPointerDown={(e) => e.target === e.currentTarget && (e.preventDefault(), hourRef.current?.focus())}>
          <input {...box} id={`${id}-h`} ref={hourRef} data-part="h" aria-label={t("hours")} value={shown("h")} style={{ "--len": Math.max(1, shown("h").length) } as CSSProperties} />
          <span className="tf-colon" aria-hidden="true">
            :
          </span>
          <input {...box} ref={minRef} data-part="m" aria-label={t("minutes")} value={shown("m")} />
          <button type="button" className="tf-open" aria-label={name} aria-haspopup="listbox" aria-expanded={open} onClick={toggle}>
            <Icon name="clock" />
          </button>
        </div>
        {open &&
          createPortal(
          <div ref={popRef} className="tf-pop" dir="ltr" style={place ?? undefined}>
            <div className="tf-col" role="listbox" aria-label={t("hours")}>
              {hours.map((h) => (
                <button key={h} type="button" role="option" aria-selected={h === shownHour} className="tf-opt" onClick={() => pickHour(h)}>
                  {twelve ? String(h) : two(h)}
                </button>
              ))}
            </div>
            <div className="tf-col" role="listbox" aria-label={t("minutes")}>
              {minutes.map((m) => (
                <button key={m} type="button" role="option" aria-selected={m === min} className="tf-opt" onClick={() => pickMinute(m)}>
                  {two(m)}
                </button>
              ))}
            </div>
          </div>
          , document.body)}
        {twelve && <SegmentedControl className="tf-half" label={name} value={pm ? "pm" : "am"} onChange={(v) => setHalf(v === "pm")} options={[{ value: "am", label: dayPeriod(false, lang) }, { value: "pm", label: dayPeriod(true, lang) }]} />}
      </div>
    </div>
  );
}
