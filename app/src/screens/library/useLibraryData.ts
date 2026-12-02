import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { LibraryChange } from "../../bindings/LibraryChange";
import type { LibraryView } from "../../bindings/LibraryView";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { VIEW_KEYS, cachedView, rememberView, sameView } from "../../shell/viewCache";


export type Mutate = (run: () => Promise<LibraryChange>) => Promise<boolean>;

export type LibraryData = { view: LibraryView | null; error: string | null; mutate: Mutate; retry: () => void };

/** Newest response wins; every mutation toasts with Undo, which refetches. */
export function useLibraryData(): LibraryData {
  const api = useApi();
  const toast = useToast();
  const { revision, bumpRevision } = useShell();
  const [state, setState] = useState<{ view: LibraryView | null; error: string | null }>(() => ({ view: cachedView<LibraryView>(api, VIEW_KEYS.library)?.view ?? null, error: null }));
  const issued = useRef(0);
  const applied = useRef(0);

  const apply = useCallback((id: number, view: LibraryView) => {
    if (id < applied.current) return;
    applied.current = id;
    rememberView(api, VIEW_KEYS.library, view);
    setState((s) => (s.error === null && sameView(s.view, view) ? s : { view, error: null }));
  }, [api]);

  const reload = useCallback(async () => {
    const id = ++issued.current;
    try {
      apply(id, await api.getLibraryView());
    } catch (e) {
      setState((s) => (s.view ? s : { view: null, error: messageOf(e) }));
    }
  }, [api, apply]);

  useEffect(() => {
    void reload();
  }, [reload, revision]);

  useEffect(() => api.onInstalledChanged(() => void reload()), [api, reload]);

  const mutating = useRef(false);
  const mutate = useCallback<Mutate>(
    async (run) => {
      if (mutating.current) return false;
      mutating.current = true;
      try {
        const change = await run();
        apply(++issued.current, change.library);
        bumpRevision();
        toast(change.toast, { undo: () => void api.undo(change.undo).then(bumpRevision, (e: unknown) => toast(messageOf(e))) });
        return true;
      } catch (e) {
        toast(messageOf(e));
        return false;
      } finally {
        mutating.current = false;
      }
    },
    [api, apply, bumpRevision, toast],
  );

  const retry = useCallback(() => {
    setState((s) => (s.view ? s : { view: null, error: null }));
    void reload();
  }, [reload]);

  return { ...state, mutate, retry };
}
