import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { DecisionRow } from "../../bindings/DecisionRow";
import type { DecisionsView } from "../../bindings/DecisionsView";
import type { RemoveOption } from "../../bindings/RemoveOption";
import type { TwinChoice } from "../../bindings/TwinChoice";
import { Button } from "../../components/Button";
import { Cover } from "../../components/Cover";
import { ToastContext } from "../../components/toast-context";
import { ShellContext } from "../../shell/context";
import { messageOf } from "../../api/errors";
import { promptsFor } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useDisplay } from "../../shell/display";
import { Dialog } from "../../components/Dialog";
import { t } from "../../i18n/t";

function RemoveMenu({ row, onRemove }: { row: DecisionRow; onRemove: (eventId: string) => void }) {
  const [open, setOpen] = useState(false);
  const [asking, setAsking] = useState<RemoveOption | null>(null);
  const box = useRef<HTMLSpanElement>(null);
  const menu = row.remove;
  useEffect(() => {
    if (!open) return;
    box.current?.querySelector<HTMLButtonElement>(".nd-menu-item")?.focus();
    const away = (e: Event) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      setOpen(false);
      box.current?.querySelector<HTMLButtonElement>("button")?.focus();
    };
    document.addEventListener("pointerdown", away);
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("pointerdown", away);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);
  if (!menu) return null;
  return (
    <span className="nd-remove" ref={box} onBlur={(e) => e.relatedTarget && !e.currentTarget.contains(e.relatedTarget) && setOpen(false)}>
      <Button size="sm" variant="ghost" aria-expanded={open} onClick={() => setOpen(!open)}>
        {menu.label}
      </Button>
      {open && (
        <span className="nd-menu" role="group" aria-label={menu.title}>
          <span className="st-row-sub">{menu.title}</span>
          {menu.options.map((o) => (
            <button
              key={o.event_id}
              type="button"
              className="nd-menu-item"
              onClick={() => {
                box.current?.querySelector<HTMLButtonElement>("button")?.focus();
                setOpen(false);
                setAsking(o);
              }}
            >
              <span className="st-row-label">{o.device}</span>
              <span className="st-row-sub">{o.text}</span>
            </button>
          ))}
          <span className="st-row-sub">{menu.note}</span>
        </span>
      )}
      {asking && (
        <Dialog
          alert
          title={menu.label}
          onClose={() => setAsking(null)}
          actions={
            <>
              <Button variant="ghost" autoFocus onClick={() => setAsking(null)}>
                {t("Cancel")}
              </Button>
              <Button
                variant="primary"
                onClick={() => {
                  setAsking(null);
                  onRemove(asking.event_id);
                }}
              >
                {t("Remove")}
              </Button>
            </>
          }
        >
          <p>{row.title}</p>
          <p>
            {asking.device} · {asking.text}
          </p>
          <p>{menu.note}</p>
        </Dialog>
      )}
    </span>
  );
}

/** "Needs your decision": one row per moment that two or more devices recorded, grouped by start time. Every word comes from Rust. */
/** The cards for sessions two devices both recorded. With `appid`, only those about that one game (the game card). */
export function NeedsDecision({ appid }: { appid?: string } = {}) {
  const api = useApi();
  const bump = useContext(ShellContext)?.bumpRevision;
  const toast = useContext(ToastContext);
  const [view, setView] = useState<DecisionsView | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => api.getSessionTwins().then(setView, () => setView(null)), [api]);
  useEffect(() => {
    void load();
  }, [load]);

  const inflight = useRef(new Set<string>());
  const once = (key: string, job: () => Promise<unknown>) => {
    if (inflight.current.has(key)) return;
    inflight.current.add(key);
    void job().finally(() => inflight.current.delete(key));
  };

  const choose = (row: DecisionRow, choice: TwinChoice, remove?: string) => {
    setError(null);
    once(row.key, () => api
      .resolveSessionTwins(
        row.sides.map((s) => s.event_id),
        choice,
        remove,
      )
      .then(
        () => {
          setDone(view?.done ?? null);
          if (view) toast?.(view.done);
          bump?.();
          return load();
        },
        (e) => setError(messageOf(e)),
      ));
  };

  const [merging, setMerging] = useState(false);
  const mergeAll = () => {
    setMerging(false);
    setError(null);
    once("merge-all", () =>
      api.mergeIdenticalTwins().then(
        (sentence) => {
          setDone(sentence);
          return load();
        },
        (e) => setError(messageOf(e)),
      ),
    );
  };

  const { tv } = useDisplay();
  const rows = (view?.rows ?? []).filter((r) => !appid || (r.covers.length === 1 && r.covers[0] === appid));
  const shown = rows.length > 0;
  const inside = useRef<HTMLElement>(null);
  const [focused, setFocused] = useState(false);
  usePrompts("decisions", promptsFor("decisions"), focused ? 2 : -1);
  usePadAction("pad-y", () => {
    if (!focused) return false;
    const at = [...(inside.current?.querySelectorAll(".nd-row") ?? [])].findIndex((el) => el.contains(document.activeElement));
    const row = rows[Math.max(at, 0)];
    if (!row) return false;
    choose(row, row.can_merge && row.suggest_merge ? "merge" : "keep_both");
    return true;
  }, { enabled: shown });
  if (!view || rows.length === 0) return done ? <p role="status" className="st-row-sub">{done}</p> : null;
  return (
    <section id="st-decisions" aria-label={view.heading} className="st-decisions nd" ref={inside} onFocus={() => setFocused(true)} onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && setFocused(false)}>
      <h3 className="st-row-label">
        {view.heading} <span className="st-badge">{rows.length}</span>
      </h3>
      <p className="st-row-sub">{view.intro}</p>
      {rows.map((row, at) => (
        <div key={row.key} className="nd-row" data-testid="decision-row">
          <span className="nd-covers">
            {row.covers.map((appid) => (
              <Cover key={appid} name={row.sides.find((s) => s.appid === appid)?.game ?? appid} appid={appid} width={44} radius={6} />
            ))}
          </span>
          <span className="st-row-text">
            <span className="st-row-label">
              {row.title}
              {row.chip && (
                <span className="nd-chip" data-merge={row.suggest_merge}>
                  {row.chip}
                </span>
              )}
            </span>
            {row.diff && <span className="st-row-sub">{row.diff}</span>}
            {row.keeps && <span className="st-row-sub">{row.keeps}</span>}
            {row.offline && <span className="st-row-sub">{row.offline}</span>}
          </span>
          <span className="st-row-actions">
            {row.can_merge && (
              <Button size="sm" variant={row.suggest_merge ? "primary" : "secondary"} onClick={() => choose(row, "merge")} {...(tv && at === 0 && row.suggest_merge ? { "data-pad-start": "" } : {})}>
                {row.merge_label}
              </Button>
            )}
            <Button size="sm" variant={row.suggest_merge || !row.can_merge ? "secondary" : "primary"} onClick={() => choose(row, "keep_both")} {...(tv && at === 0 && !(row.can_merge && row.suggest_merge) ? { "data-pad-start": "" } : {})}>
              {row.keep_label}
            </Button>
            <RemoveMenu row={row} onRemove={(id) => choose(row, "remove", id)} />
          </span>
        </div>
      ))}
      {view.merge_all && (
        <button type="button" className="st-link" onClick={() => setMerging(true)}>
          {view.merge_all}
        </button>
      )}
      {merging && view.merge_all && (
        <Dialog
          alert
          title={view.merge_all}
          onClose={() => setMerging(false)}
          actions={
            <>
              <Button variant="ghost" autoFocus onClick={() => setMerging(false)}>
                {t("Cancel")}
              </Button>
              <Button variant="primary" onClick={mergeAll}>
                {view.merge_all}
              </Button>
            </>
          }
        >
          {view.rows
            .filter((r) => r.suggest_merge && r.can_merge)
            .map((r) => (
              <p key={r.key}>
                {r.title}
                {r.keeps && <> · {r.keeps}</>}
              </p>
            ))}
        </Dialog>
      )}
      {done && (
        <p role="status" className="st-row-sub">
          {done}
        </p>
      )}
      {error && (
        <p role="alert" className="st-row-sub">
          {error}
        </p>
      )}
    </section>
  );
}
