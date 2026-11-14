import { useEffect, useRef } from "react";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import "../styles/tv-pickers.css";
import { useLayer } from "../shell/context";
import { LAYER_RANK } from "./promptRegistry";
import { promptsFor } from "./prompts";
import { useLineNav } from "./useLineNav";
import { usePadAction } from "./usePadAction";
import { usePrompts } from "./usePrompts";

export type ListOption = { value: string; label: string; hint?: string; icon?: string; iconFill?: boolean; /** A CSS colour for the icon. */ tone?: string; disabled?: boolean };

export type ListChoiceProps = {
  title: string;
  kicker?: string;
  options: ReadonlyArray<ListOption>;
  value: string;
  onPick: (value: string) => void;
  onClose: () => void;
};

/**
 * A short list a pad can drive, in place of a native select (frame 1r: "a choice opens as a short in-place list"). The current
 * value is marked and holds focus when the list opens; up and down move, A picks, B closes, and the dialog focus trap puts focus
 * back on whatever opened it.
 */
export function ListChoice({ title, kicker, options, value, onPick, onClose }: ListChoiceProps) {
  useLayer("choice", true, onClose);
  usePrompts("choice", promptsFor("choice"), LAYER_RANK + 1);
  const list = useRef<HTMLDivElement>(null);
  useLineNav(list, "y");
  usePadAction("pad-menu", () => list.current?.contains(document.activeElement) ?? false, { overLayers: true });

  useEffect(() => {
    const rows = list.current?.querySelectorAll<HTMLElement>("[role='option']");
    const current = Array.from(rows ?? []).find((r) => r.getAttribute("aria-selected") === "true" && !(r as HTMLButtonElement).disabled);
    current?.focus();
  }, []);

  const pick = (o: ListOption) => {
    onClose();
    onPick(o.value);
  };

  return (
    <Dialog title={title} kicker={kicker} onClose={onClose} className="pad-choice">
      <div ref={list} role="listbox" aria-label={title} className="pad-choice-list">
        {options.map((o) => (
          <button
            key={o.value}
            type="button"
            role="option"
            aria-selected={o.value === value}
            disabled={o.disabled}
            data-line-item=""
            className="pad-choice-row"
            onClick={() => pick(o)}
          >
            {o.icon && (
              <span className="pad-choice-icon" style={o.tone ? { color: o.tone } : undefined}>
                <Icon name={o.icon} fill={o.iconFill} />
              </span>
            )}
            <span className="pad-choice-text">
              <span className="pad-choice-label">{o.label}</span>
              {o.hint && <span className="pad-choice-hint">{o.hint}</span>}
            </span>
            {o.value === value && <Icon name="check" className="pad-choice-mark" />}
          </button>
        ))}
      </div>
    </Dialog>
  );
}
