import { useEffect, useId, useRef, useState } from "react";
import type { ConnectorLine as Line } from "../../bindings/ConnectorLine";
import type { LineActionKind } from "../../bindings/LineActionKind";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { t } from "../../i18n/t";

type Props = {
  line: Line;
  /** The one lit Reconnect on a screen (v22 frame 08); every later one is plain. */
  lit?: boolean;
  disabled?: boolean;
  /** Replaces the line's words while a sync of this store is running (the live "18 of 48 games"). */
  liveText?: string | null;
  onAction: (kind: LineActionKind) => void;
  onSyncNow?: () => void;
};

function Why({ copy }: { copy: NonNullable<Line["why"]> }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const box = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    document.addEventListener("keydown", key, true);
    return () => document.removeEventListener("keydown", key, true);
  }, [open]);
  return (
    <span className="st-why" ref={box}>
      <Button size="sm" variant="ghost" aria-expanded={open} aria-controls={id} onClick={() => setOpen((v) => !v)}>
        {copy.button}
      </Button>
      {open && (
        <span id={id} role="note" className="st-why-pop">
          <strong>{copy.title}</strong>
          <span>{copy.body}</span>
        </span>
      )}
    </span>
  );
}

/** The one connector row's status line, shared by every store and every state (v22 frame 08). */
export function ConnectorLineView({ line, lit, disabled, liveText, onAction, onSyncNow }: Props) {
  const text = line.state === "syncing" && liveText ? liveText : line.text;
  const kind = line.action?.kind;
  return (
    <span className="st-line" data-state={line.state} data-tone={line.tone} role={line.tone === "late" ? "status" : undefined}>
      <span className="st-line-text">
        {line.icon && <Icon name={line.icon} size={16} />}
        <span>{text}</span>
      </span>
      {line.action && (
        <Button size="sm" variant={kind === "reconnect" && lit ? "primary" : "secondary"} disabled={disabled && kind !== "cancel"} onClick={() => onAction(line.action!.kind)}>
          {line.action.label}
        </Button>
      )}
      {line.sync_now && onSyncNow && (
        <Button size="sm" variant="ghost" disabled={disabled} onClick={onSyncNow}>
          {t("Refresh")}
        </Button>
      )}
      {line.why && <Why copy={line.why} />}
    </span>
  );
}
