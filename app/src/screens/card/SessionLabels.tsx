import "../../styles/card.css";
import { useEffect, useRef, useState } from "react";
import type { ClockOff } from "../../bindings/ClockOff";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { t, tp } from "../../i18n/t";

type Label = "clock" | "recovered" | "edited" | "typed";

type Labelled = { edited: boolean; recovered: boolean; clock_off: ClockOff | null; typed: boolean };

/** The labels a session wears, the one asking for a look first. */
function labelsOf(s: Labelled): Label[] {
  const out: Label[] = [];
  if (s.clock_off) out.push("clock");
  if (s.recovered) out.push("recovered");
  if (s.edited) out.push("edited");
  if (s.typed) out.push("typed");
  return out;
}

const ICON: Record<Label, string> = { clock: "clock-countdown", recovered: "lifebuoy", edited: "pencil-simple", typed: "hand" };

function title(label: Label): string {
  if (label === "clock") return t("Clock looked wrong");
  if (label === "recovered") return t("Recovered after a crash");
  if (label === "edited") return t("Edited");
  return t("Typed by hand");
}

/** "about 40 minutes", "about 2 hours". */
function lead(minutes: number): string {
  const mins = Math.max(1, Math.round(minutes));
  const hours = Math.round(minutes / 60);
  return minutes < 60 ? tp(mins, "about {} minute", "about {} minutes") : tp(hours, "about {} hour", "about {} hours");
}

function note(label: Label, clock: ClockOff | null): string {
  if (label === "clock" && clock) {
    if (clock.seen_by && clock.seen_by !== clock.device) {
      return t("The clocks on {} and {} were {} apart when this synced, so these times may be off.", clock.device, clock.seen_by, lead(clock.minutes));
    }
    return t("The clock on {} and another device were {} apart when this synced, so these times may be off.", clock.device, lead(clock.minutes));
  }
  if (label === "recovered") return t("Moth closed while this was recording. It was saved up to the last minute Moth saw, so it may end a little early.");
  if (label === "edited") return t("You changed the start or the length of this session.");
  return t("You added this with Log missed play. Moth didn't record it.");
}

export type LabelActions = { onKeep?: () => void; onEdit?: () => void };

/** A session's label as a small button; it opens its note in the row, below, with the actions that answer it. */
function SessionLabel({ label, clock, onKeep, onEdit }: { label: Label; clock: ClockOff | null } & LabelActions) {
  const btn = useRef<HTMLButtonElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (!open) return;
    pop.current?.scrollIntoView?.({ block: "nearest" });
    const away = (e: PointerEvent) => !btn.current?.contains(e.target as Node) && !pop.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopImmediatePropagation();
      setOpen(false);
      btn.current?.focus();
    };
    document.addEventListener("pointerdown", away);
    window.addEventListener("keydown", esc, true);
    return () => {
      document.removeEventListener("pointerdown", away);
      window.removeEventListener("keydown", esc, true);
    };
  }, [open]);

  const act = (f: () => void) => () => {
    setOpen(false);
    f();
  };
  const edit = (label === "clock" || label === "recovered") && onEdit;
  const keep = label === "clock" && onKeep;

  return (
    <span className="sl-wrap">
      <button ref={btn} type="button" className="cd-badge sl-label" data-label={label} aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <Icon name={ICON[label]} />
        {title(label)}
      </button>
      {open && (
        <div ref={pop} className="sl-pop" role="group" aria-label={title(label)} data-label={label}>
          <b>
            <Icon name={ICON[label]} />
            {title(label)}
          </b>
          <p>{note(label, clock)}</p>
          {(edit || keep) && (
            <div className="sl-pop-actions">
              {edit && (
                <Button variant="secondary" size="sm" onClick={act(edit)}>
                  {t("Edit times")}
                </Button>
              )}
              {keep && (
                <Button variant="primary" size="sm" onClick={act(keep)}>
                  {t("Keep these times")}
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </span>
  );
}

/** Every label a session wears; `typed` is the caller's kind check (manual in Stats, logged on the card). */
export function SessionLabels({ s, ...actions }: { s: Labelled } & LabelActions) {
  return (
    <>
      {labelsOf(s).map((l) => (
        <SessionLabel key={l} label={l} clock={s.clock_off} {...actions} />
      ))}
    </>
  );
}
