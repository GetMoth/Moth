import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { ProblemRow } from "../../bindings/ProblemRow";
import type { ProblemsView } from "../../bindings/ProblemsView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { promptsFor } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { useSync } from "../../shell/sync";
import { messageOf } from "../../shell/useUndoable";
import { wantSection } from "./target";
import { t } from "../../i18n/t";

const FIXED_SHOWN_MS = 4000;
const POLL_MS = 5000;

/** Things Moth noticed: a row per problem with its cause, what to try, one action and a Send a report link. A fixed one shows "Fixed" for a moment, then leaves. */
export function ProblemsList() {
  const api = useApi();
  const toast = useToast();
  const { go, openDialog } = useShell();
  const sync = useSync();
  const [view, setView] = useState<ProblemsView | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [gone, setGone] = useState<ReadonlySet<string>>(new Set());
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());

  const load = useCallback(
    () =>
      api.getProblemsView().then((next) => {
        const stillFixed = new Set(next.rows.filter((r) => r.fixed).map((r) => r.id));
        for (const [id, t] of timers.current) {
          if (stillFixed.has(id)) continue;
          clearTimeout(t);
          timers.current.delete(id);
        }
        setGone((g) => {
          const keep = [...g].filter((id) => stillFixed.has(id));
          return keep.length === g.size ? g : new Set(keep);
        });
        setView(next);
      }, () => undefined),
    [api],
  );
  useEffect(() => {
    void load();
    const t = setInterval(() => void (document.hidden ? undefined : load()), POLL_MS);
    return () => clearInterval(t);
  }, [load]);
  useEffect(() => {
    const pending = timers.current;
    return () => pending.forEach(clearTimeout);
  }, []);
  useEffect(() => {
    for (const r of view?.rows ?? []) {
      if (!r.fixed || timers.current.has(r.id)) continue;
      timers.current.set(
        r.id,
        setTimeout(() => setGone((g) => new Set(g).add(r.id)), FIXED_SHOWN_MS),
      );
    }
  }, [view]);

  const act = (row: ProblemRow) => {
    switch (row.action) {
      case "send_report":
        openDialog({ kind: "send-report", problem: row.id });
        break;
      case "retry":
        sync.start("all");
        break;
      case "reconnect":
        wantSection("stores");
        go("settings");
        break;
      case "open_sync_settings":
      case "choose_folder":
        wantSection("devices");
        go("settings");
        break;
      default:
        toast(messageOf(new Error(t("Nothing to do here."))));
    }
  };

  const { tv } = useDisplay();
  const [focused, setFocused] = useState(false);
  usePrompts("problems", promptsFor("problems"), focused ? 2 : -1);
  usePadAction("pad-x", () => (focused ? (openDialog({ kind: "send-report", problem: open ?? undefined }), true) : false), { enabled: focused });
  usePadAction("back", () => (focused && open ? (setOpen(null), true) : false), { enabled: focused && open !== null });

  if (!view) return null;
  const rows = view.rows.filter((r) => !gone.has(r.id));
  return (
    <div className="st-problems" data-row="problems-list" onFocus={() => setFocused(true)} onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && setFocused(false)}>
      <h3 className="st-problems-h m-sr-only">{view.heading}</h3>
      <p className="st-note">{view.subtitle}</p>
      {rows.length === 0 && <p className="st-note">{view.empty}</p>}
      {rows.map((r, at) => {
        const expanded = open === r.id && !r.fixed;
        return (
          <div key={r.id} className="st-problem" data-problem={r.id} data-fixed={r.fixed ? "1" : undefined} data-open={expanded ? "1" : undefined}>
            <button type="button" className="st-problem-head" aria-expanded={expanded} disabled={r.fixed} onClick={() => setOpen(expanded ? null : r.id)} {...(tv && at === 0 ? { "data-pad-start": "" } : {})}>
              <span className="st-problem-icon">
                <Icon name={r.icon} size={18} />
              </span>
              <span className="st-row-text">
                <span className="st-row-label">{r.title}</span>
                <span className="st-row-sub">{r.seen}</span>
              </span>
              {r.fixed ? <span className="st-problem-fixed">{view.fixed_label}</span> : <Icon name={expanded ? "caret-up" : "caret-down"} size={14} />}
            </button>
            {expanded && (
              <div className="st-problem-body">
                {r.cause && <p className="st-problem-cause">{r.cause}</p>}
                {r.fixes.length > 0 && (
                  <>
                    <p className="st-problem-try">{view.try_heading}</p>
                    <ul className="st-problem-fixes">
                      {r.fixes.map((f) => (
                        <li key={f}>{f}</li>
                      ))}
                    </ul>
                  </>
                )}
                <div className="st-problem-actions">
                  {r.action && (
                    <Button size="sm" variant="secondary" onClick={() => act(r)}>
                      {r.action_label ?? view.send_cta}
                    </Button>
                  )}
                  {r.send_link && (
                    <Button size="sm" variant="ghost" onClick={() => openDialog({ kind: "send-report", problem: r.id })}>
                      {r.send_link}
                    </Button>
                  )}
                </div>
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
