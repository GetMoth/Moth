import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useApi } from "../api";
import type { SyncProgress } from "../bindings/SyncProgress";
import type { SyncStatus } from "../bindings/SyncStatus";
import { useToast } from "../components/toast-context";
import { useCommands, useShell, type Command } from "./context";
import { PartBoundary } from "./ScreenBoundary";
import { ArrivalsPrompt } from "./ArrivalsPrompt";
import { FillHoursPrompt } from "./FillHoursPrompt";
import { SyncContext, summaryText, useSync } from "./sync";
import type { SyncScope } from "../bindings/SyncScope";
import { messageOf } from "./useUndoable";
import { sameJson, sharedSettingsView } from "./sharedSettingsView";

function SyncCommands() {
  const { scope, copy, start, cancel } = useSync();
  const toast = useToast();
  const commands = useMemo<Command[]>(() => {
    if (!copy) return [];
    if (scope !== null) return [{ id: "sync-cancel", label: copy.cancel_command, icon: "x-circle", run: cancel }];
    const off = copy.sync_all_off;
    return [{ id: "sync-all", label: copy.sync_command, sub: off ?? undefined, icon: "arrows-clockwise", run: off ? () => toast(off) : () => start("all") }];
  }, [scope, copy, start, cancel, toast]);
  useCommands("sync", commands);
  return null;
}

/** One sync at a time for the whole app: Settings and the command palette share this state. */
export function SyncProvider({ children }: { children: ReactNode }) {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const { revision, bumpRevision } = shell;
  const [scope, setScope] = useState<SyncScope | null>(null);
  const [progress, setProgress] = useState<SyncProgress | null>(null);
  const [copy, setCopy] = useState<SyncStatus | null>(null);

  useEffect(() => api.onSyncProgress(setProgress), [api]);

  useEffect(() => {
    let live = true;
    sharedSettingsView(api, revision).then(
      (v) => live && setCopy((prev) => sameJson(prev, v.stores.status)),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision]);

  const running = useRef<symbol | null>(null);
  const waiting = useRef<(() => void)[]>([]);

  const start = useCallback(
    (id: SyncScope, onEnd?: () => void) => {
      if (onEnd) waiting.current.push(onEnd);
      if (running.current) return;
      const mine = Symbol(id);
      running.current = mine;
      const release = () => {
        if (running.current !== mine) return;
        running.current = null;
        setScope(null);
        setProgress(null);
        const ended = waiting.current;
        waiting.current = [];
        ended.forEach((cb) => cb());
      };
      try {
        setScope(id);
        setProgress(null);
        const run = id === "all" ? api.syncLibrary() : api.syncStore(id);
        run
          .then(
            (summary) => {
              toast(summaryText(summary));
              bumpRevision();
            },
            (e: unknown) => toast(messageOf(e)),
          )
          .finally(release);
      } catch (e) {
        release();
        toast(messageOf(e));
      }
    },
    [api, toast, bumpRevision],
  );

  const cancel = useCallback(() => void api.cancelSync().catch((e: unknown) => toast(messageOf(e))), [api, toast]);
  const value = useMemo(() => ({ scope, progress, copy, start, cancel }), [scope, progress, copy, start, cancel]);
  return (
    <SyncContext.Provider value={value}>
      <SyncCommands />
      <PartBoundary api={api} part="arrivals prompt">
        <ArrivalsPrompt scope={scope} />
      </PartBoundary>
      <PartBoundary api={api} part="hours prompt">
        <FillHoursPrompt scope={scope} />
      </PartBoundary>
      {children}
    </SyncContext.Provider>
  );
}
