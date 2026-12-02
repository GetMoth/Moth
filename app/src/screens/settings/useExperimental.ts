import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { ConnectorButton } from "../../bindings/ConnectorButton";
import type { ConnectorRow } from "../../bindings/ConnectorRow";
import type { ExperimentalChange } from "../../bindings/ExperimentalChange";
import type { ExperimentalView } from "../../bindings/ExperimentalView";
import type { LineActionKind } from "../../bindings/LineActionKind";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";

export type Experimental = ReturnType<typeof useExperimental>;

/** Settings → Stores: the experimental connectors (Phase 15b). Every one is listed; the switch turns them all on or off, and connecting one turns it on. */
export function useExperimental() {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const [view, setView] = useState<ExperimentalView | null>(null);
  const [connecting, setConnecting] = useState<string | null>(null);
  const inflight = useRef(new Set<string>());
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());

  const reload = useCallback(() => {
    api.getExperimental().then(setView, (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);
  useEffect(reload, [reload]);

  const done = useCallback(
    (change: ExperimentalChange) => {
      setView(change.view);
      if (change.toast) toast(change.toast);
      shell.bumpRevision();
    },
    [shell, toast],
  );

  const apply = (key: string, run: () => Promise<ExperimentalChange>) => {
    if (inflight.current.has(key)) return;
    inflight.current.add(key);
    setBusy(new Set(inflight.current));
    run()
      .then(done, (e: unknown) => toast(messageOf(e)))
      .finally(() => {
        inflight.current.delete(key);
        setBusy(new Set(inflight.current));
      });
  };

  /** The backend refuses anything unofficial while the switch is off, so Connect turns it on first. */
  const connect = (id: string) => {
    if (view?.on) return setConnecting(id);
    api.setExperimental(true).then(
      (change) => {
        setView(change.view);
        setConnecting(id);
      },
      (e: unknown) => toast(messageOf(e)),
    );
  };

  const act = (row: ConnectorRow, b: ConnectorButton) => {
    if (b.kind === "connect") return connect(row.id);
    if (b.kind === "turn_on" || b.kind === "turn_off") return apply(row.id, () => api.setConnectorOff(row.id, b.kind === "turn_off"));
    apply(row.id, () => (b.kind === "sync" ? api.syncExperimental(row.id) : api.disconnectExperimental(row.id)));
  };

  const onLine = (row: ConnectorRow, kind: LineActionKind) => {
    if (kind === "connect" || kind === "reconnect") return connect(row.id);
    if (kind !== "cancel") apply(row.id, () => api.syncExperimental(row.id));
  };

  return { view, busy, apply, act, onLine, connecting, close: () => setConnecting(null), done, reload, sync: (id: string) => apply(id, () => api.syncExperimental(id)), toggle: (on: boolean) => apply("switch", () => api.setExperimental(on)) };
}

