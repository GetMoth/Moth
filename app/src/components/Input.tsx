import { cx } from "./cx";
import { useId, useRef, useState, type ChangeEvent, type InputHTMLAttributes, type MouseEvent, type ReactNode, type SelectHTMLAttributes, type TextareaHTMLAttributes } from "react";
import { ListChoice } from "../pad/ListChoice";
import { useTvKeyboard } from "../pad/useTvKeyboard";
import { useDisplay } from "../shell/display";
import { Icon } from "./Icon";
import { t } from "../i18n/t";

type FieldProps = { label?: string; hint?: ReactNode };

function Field({ label, hint, id, children }: FieldProps & { id: string; children: (hintId: string | undefined) => ReactNode }) {
  const hid = hint ? `${id}-hint` : undefined;
  return (
    <div className="field m-field">
      {label && <label htmlFor={id}>{label}</label>}
      {children(hid)}
      {hint && <div id={hid} className="m-field-hint">{hint}</div>}
    </div>
  );
}

export type InputProps = FieldProps & InputHTMLAttributes<HTMLInputElement>;

export function Input({ label, hint, id, className, onClick, ...rest }: InputProps) {
  const auto = useId();
  const fid = id ?? auto;
  const field = useRef<HTMLInputElement>(null);
  const kb = useTvKeyboard(field, label ?? rest["aria-label"] ?? t("Text"), { secret: rest.type === "password", placeholder: rest.placeholder });
  return (
    <Field label={label} hint={hint} id={fid}>
      {(hid) => (
        <>
          <input
            id={fid}
            ref={field}
            className={cx("input", className)}
            {...rest}
            aria-describedby={cx(hid, rest["aria-describedby"]) || undefined}
            {...kb.props}
            onClick={(e) => {
              onClick?.(e);
              kb.props.onClick?.(e);
            }}
          />
          {kb.dialog}
        </>
      )}
    </Field>
  );
}

export type SelectOption = { value: string; label: string };
export type ChoiceSelectProps = { options: ReadonlyArray<SelectOption>; /** What the list is called on a pad; defaults to the aria-label. */ title?: string } & SelectHTMLAttributes<HTMLSelectElement>;

function PadSelect({ options, title, id, className, value, disabled, onChange, ...rest }: ChoiceSelectProps) {
  const [open, setOpen] = useState(false);
  const current = options.find((o) => o.value === String(value ?? ""));
  const name = title ?? rest["aria-label"] ?? t("Choose");
  return (
    <>
      <button type="button" id={id} className={cx("pad-select", className)} aria-haspopup="listbox" aria-expanded={open} aria-label={rest["aria-label"]} aria-describedby={rest["aria-describedby"]} disabled={disabled} onClick={() => setOpen(true)}>
        <span>{current?.label ?? ""}</span>
        <Icon name="caret-down" />
      </button>
      {open && (
        <ListChoice
          title={name}
          options={options}
          value={String(value ?? "")}
          onPick={(v) => onChange?.({ target: { value: v }, currentTarget: { value: v } } as unknown as ChangeEvent<HTMLSelectElement>)}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}

/** A native select on the desktop. In TV mode a button that opens a `ListChoice`, answering `onChange` with `{ target: { value } }` so the call sites stay as they are. */
export function ChoiceSelect({ options, title, ...rest }: ChoiceSelectProps) {
  const { tv } = useDisplay();
  if (tv) return <PadSelect options={options} title={title} {...rest} />;
  return (
    <select {...rest}>
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

export type SelectProps = FieldProps & { options: ReadonlyArray<SelectOption> } & SelectHTMLAttributes<HTMLSelectElement>;

export function Select({ label, hint, id, options, className, ...rest }: SelectProps) {
  const auto = useId();
  const fid = id ?? auto;
  return (
    <Field label={label} hint={hint} id={fid}>
      {(hid) => <ChoiceSelect id={fid} className={cx("input", className)} title={label} options={options} {...rest} aria-describedby={cx(hid, rest["aria-describedby"]) || undefined} />}
    </Field>
  );
}

/** A bare text box (no label or wrapper) that opens the on-screen keyboard on a pad; on the desktop it is the plain `<input>`. */
export function PlainInput({ onClick, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  const field = useRef<HTMLInputElement>(null);
  const kb = useTvKeyboard(field, rest["aria-label"] ?? rest.placeholder ?? t("Text"), { placeholder: rest.placeholder });
  return (
    <>
      <input
        ref={field}
        {...rest}
        {...kb.props}
        onClick={(e: MouseEvent<HTMLInputElement>) => {
          onClick?.(e);
          kb.props.onClick?.(e);
        }}
      />
      {kb.dialog}
    </>
  );
}

export function PlainTextarea({ keyboardTitle, onClick, ...rest }: TextareaHTMLAttributes<HTMLTextAreaElement> & { keyboardTitle?: string }) {
  const field = useRef<HTMLTextAreaElement>(null);
  const kb = useTvKeyboard(field, keyboardTitle ?? rest["aria-label"] ?? rest.placeholder ?? t("Text"), { placeholder: rest.placeholder });
  return (
    <>
      <textarea
        ref={field}
        {...rest}
        {...kb.props}
        onClick={(e: MouseEvent<HTMLTextAreaElement>) => {
          onClick?.(e);
          kb.props.onClick?.(e);
        }}
      />
      {kb.dialog}
    </>
  );
}
