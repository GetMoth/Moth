import { useCallback, useEffect, useRef } from "react";
import { Icon } from "../components/Icon";
import "../styles/tv-keyboard.css";
import { cx } from "../components/cx";
import { useDisplay } from "../shell/display";
import { ARROWS, type Dir } from "../shell/tv";
import { DEFAULT_KEY, ROWS, applyKey, find, stepKey, type KeyDef } from "./keyboardLayout";
import { lastKey, rememberKey } from "./keyboardMemory";
import { LAYER_RANK } from "./promptRegistry";
import { promptsFor } from "./prompts";
import { usePadAction } from "./usePadAction";
import { usePrompts } from "./usePrompts";
import { t } from "../i18n/t";

export type KeyboardProps = {
  /** The text now; a function when the field keeps its own state. */
  value: string | (() => string);
  onChange: (next: string) => void;
  /** Menu, or the Show results key. */
  onSubmit: () => void;
  /** B. Without it B is left to the screen around the keyboard. */
  onClose?: () => void;
  /** Focus a key when the keyboard appears (the last one used). */
  autoFocus?: boolean;
  /** The keyboard sits in a dialog: its button bindings answer while the dialog is the top layer. */
  inLayer?: boolean;
  /** The submit key and Menu prompt; the search keyboard shows results, a field in a dialog is Done. */
  submitLabel?: string;
  className?: string;
};

/**
 * An on-screen keyboard for the controller (frame 1k): A types, X deletes, Y adds a space, Menu is Show results and B closes.
 * It only edits text through `onChange`, so it drives any field: see `useKeyboardFor` for a plain `<input>`.
 */
export function Keyboard({ value, onChange, onSubmit, onClose, autoFocus = false, inLayer = false, submitLabel, className }: KeyboardProps) {
  const { tv } = useDisplay();
  const root = useRef<HTMLDivElement>(null);
  const latest = useRef({ value, onChange, onSubmit });
  useEffect(() => {
    latest.current = { value, onChange, onSubmit };
  });
  usePrompts("keyboard", promptsFor("keyboard", { submit: submitLabel }), inLayer ? LAYER_RANK : 5);

  const keyEl = (id: string) => Array.from(root.current?.querySelectorAll<HTMLElement>("[data-key]") ?? []).find((el) => el.dataset.key === id) ?? null;
  const inside = () => !!root.current && root.current.contains(document.activeElement);

  useEffect(() => {
    if (autoFocus) (keyEl(lastKey()) ?? keyEl(DEFAULT_KEY))?.focus();
  }, [autoFocus]);

  const press = useCallback((key: KeyDef) => {
    const { value: v, onChange: change, onSubmit: submit } = latest.current;
    if (key.kind === "submit") submit();
    else {
      const next = applyKey(typeof v === "function" ? v() : v, key);
      latest.current.value = next;
      change(next);
    }
  }, []);

  const move = useCallback((dir: Dir): boolean => {
    const id = (document.activeElement as HTMLElement | null)?.dataset.key;
    const at = id ? find(id) : undefined;
    if (!at || !inside()) return false;
    const to = stepKey(at, dir);
    keyEl(ROWS[to.row]![to.col]!.id)?.focus();
    return true;
  }, []);

  const opts = { enabled: tv, overLayers: inLayer };
  usePadAction("pad-up", () => move(ARROWS.ArrowUp!), opts);
  usePadAction("pad-down", () => move(ARROWS.ArrowDown!), opts);
  usePadAction("pad-left", () => move(ARROWS.ArrowLeft!), opts);
  usePadAction("pad-right", () => move(ARROWS.ArrowRight!), opts);
  usePadAction("pad-x", () => (inside() ? (press(ROWS[4]![1]!), true) : false), opts);
  usePadAction("pad-y", () => (inside() ? (press(ROWS[4]![0]!), true) : false), opts);
  usePadAction("pad-menu", () => (inside() ? (latest.current.onSubmit(), true) : false), opts);
  usePadAction("back", () => (onClose && inside() ? (onClose(), true) : false), { enabled: tv && !!onClose, overLayers: inLayer });

  return (
    <div ref={root} className={cx("kb", className)} role="group" aria-label={t("On-screen keyboard")} onKeyDown={(e) => {
      const dir = ARROWS[e.key];
      if (dir && move(dir)) e.preventDefault();
    }}>
      {ROWS.map((row, r) => (
        <div key={r} className="kb-row">
          {row.map((k) => (
            <button
              key={k.id}
              type="button"
              className="kb-key"
              data-key={k.id}
              data-kind={k.kind}
              style={{ gridColumn: `span ${k.span}` }}
              onFocus={() => rememberKey(k.id)}
              onClick={() => press(k)}
            >
              {k.icon && <Icon name={k.icon} />}
              {k.kind === "submit" ? (submitLabel ?? t("Show results")) : k.kind === "space" ? t("Space") : k.kind === "delete" ? t("Delete") : k.kind === "clear" ? t("Clear") : k.label}
            </button>
          ))}
        </div>
      ))}
    </div>
  );
}
