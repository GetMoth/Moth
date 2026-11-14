import { useId, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../components/Icon";
import { useFocusTrap } from "../../components/useFocusTrap";
import { ListChoice } from "../../pad/ListChoice";
import { useDisplay } from "../../shell/display";

export type PopItem = {
  id: string;
  label: string;
  icon?: string;
  iconFill?: boolean;
  hint?: string;
  /** Icon colour. */
  tone?: string;
  /** Drawn in coral under a divider. */
  danger?: boolean;
  /** `true` or `false` makes the row a radio; leave it out for a plain action. */
  selected?: boolean;
  disabled?: boolean;
  run: () => void;
};

export type TriggerProps = { "aria-haspopup": "menu" | "listbox"; "aria-expanded": boolean; "aria-controls"?: string; onClick: () => void };

type Props = {
  label: string;
  items: ReadonlyArray<PopItem>;
  trigger: (props: TriggerProps, open: boolean) => ReactNode;
  footer?: ReactNode;
  align?: "start" | "end";
  width?: number;
};

function Panel({ label, id, items, footer, align, width, onClose }: Omit<Props, "trigger"> & { id: string; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onClose);
  const move = (e: React.KeyboardEvent) => {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const rows = Array.from(ref.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not([disabled])') ?? []);
    const at = rows.indexOf(document.activeElement as HTMLElement);
    rows[(at + step + rows.length) % rows.length]?.focus();
  };
  const danger = items.findIndex((i) => i.danger);
  return (
    <>
      <div className="cd-pop-scrim" onClick={onClose} />
      <div ref={ref} id={id} role="menu" aria-label={label} className="cd-pop" data-align={align} style={width ? { width } : undefined} onKeyDown={move}>
        {items.map((i, at) => (
          <button
            key={i.id}
            type="button"
            role={i.selected === undefined ? "menuitem" : "menuitemradio"}
            aria-checked={i.selected}
            disabled={i.disabled}
            className="cd-pop-row"
            data-danger={i.danger || undefined}
            data-divided={at === danger && at > 0 ? "" : undefined}
            onClick={() => {
              onClose();
              i.run();
            }}
          >
            {i.icon && <Icon name={i.icon} fill={i.iconFill} className="cd-pop-icon" />}
            <span className="cd-pop-text">
              <span>{i.label}</span>
              {i.hint && <span className="cd-pop-hint">{i.hint}</span>}
            </span>
          </button>
        ))}
        {footer && <div className="cd-pop-foot">{footer}</div>}
      </div>
    </>
  );
}

/**
 * A small menu opened from a button. On a pad it becomes the short in-place list (`ListChoice`) every other choice uses, so the
 * same rows work with a controller; on a desktop it drops under its button and keeps focus inside until closed.
 */
export function PopMenu({ label, items, trigger, footer, align = "start", width }: Props) {
  const { tv } = useDisplay();
  const [open, setOpen] = useState(false);
  const id = useId();
  const close = () => setOpen(false);
  const props: TriggerProps = { "aria-haspopup": tv ? "listbox" : "menu", "aria-expanded": open, "aria-controls": open ? id : undefined, onClick: () => setOpen((o) => !o) };
  return (
    <span className="cd-pop-wrap">
      {trigger(props, open)}
      {open &&
        (tv ? (
          <ListChoice
            title={label}
            options={items.map((i) => ({ value: i.id, label: i.label, hint: i.hint, icon: i.icon, iconFill: i.iconFill, tone: i.danger ? "var(--k-e38fa0, #e38fa0)" : i.tone, disabled: i.disabled }))}
            value={items.find((i) => i.selected)?.id ?? ""}
            onPick={(v) => items.find((i) => i.id === v)?.run()}
            onClose={close}
          />
        ) : (
          <Panel label={label} id={id} items={items} footer={footer} align={align} width={width} onClose={close} />
        ))}
    </span>
  );
}
