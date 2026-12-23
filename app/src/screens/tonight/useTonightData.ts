import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { TonightChange } from "../../bindings/TonightChange";
import type { TonightView } from "../../bindings/TonightView";
import { useToast } from "../../components/toast-context";
import { useOverlays } from "../../shell/overlayContext";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { VIEW_KEYS, cachedView, forgetMatching, rememberView, sameView } from "../../shell/viewCache";

export const RECORDING_REFRESH_MS = 60_000;


export type Mutate = (run: () => Promise<TonightChange>) => Promise<boolean>;

export type TonightData = {
  view: TonightView | null;
  error: string | null;
  fetchedAt: number;
  reload: () => Promise<void>;
  mutate: Mutate;
};

/** Newest response wins: a slow reload never overwrites a mutation's fresher view. */
export function useTonightData(): TonightData {
  const api = useApi();
  const toast = useToast();
  const { revision } = useShell();
  const { takeDeclinedNote } = useOverlays();
  const [state, setState] = useState<{ view: TonightView | null; error: string | null; fetchedAt: number }>(() => {
    const hit = cachedView<TonightView>(api, VIEW_KEYS.tonight);
    return { view: hit?.view ?? null, error: null, fetchedAt: hit?.at ?? 0 };
  });
  const issued = useRef(0);
  const applied = useRef(0);

  const apply = useCallback((id: number, view: TonightView) => {
    if (id < applied.current) return;
    applied.current = id;
    const at = Date.now();
    rememberView(api, VIEW_KEYS.tonight, view, at);
    setState((s) => (s.error === null && sameView(s.view, view) ? s : { view, error: null, fetchedAt: at }));
  }, [api]);

  const reload = useCallback(async () => {
    const id = ++issued.current;
    try {
      apply(id, await api.getTonightView());
    } catch (e) {
      setState((s) => (s.view ? s : { ...s, error: messageOf(e) }));
    }
  }, [api, apply]);

  useEffect(() => {
    void reload();
  }, [reload, revision]);

  const recording = state.view?.now.state === "recording";
  useEffect(() => {
    if (!recording) return;
    const poll = setInterval(() => void (document.hidden ? undefined : reload()), RECORDING_REFRESH_MS);
    return () => clearInterval(poll);
  }, [recording, reload]);

  useEffect(() => {
    const onVisible = () => {
      if (!document.hidden) void reload();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => document.removeEventListener("visibilitychange", onVisible);
  }, [reload]);

  useEffect(() => api.onInstalledChanged(() => void reload()), [api, reload]);

  const mutating = useRef(false);
  const mutate = useCallback<Mutate>(
    async (run) => {
      if (mutating.current) return false;
      mutating.current = true;
      try {
        const change = await run();
        forgetMatching(api, (key) => key === VIEW_KEYS.library || key.startsWith("year:"));
        apply(++issued.current, change.view);
        if (!change.undo) return true;
        toast(takeDeclinedNote() ?? change.toast, { undo: () => void api.undo(change.undo).then(reload, (e: unknown) => toast(messageOf(e))) });
        return true;
      } catch (e) {
        takeDeclinedNote();
        toast(messageOf(e));
        return false;
      } finally {
        mutating.current = false;
      }
    },
    [api, apply, reload, toast, takeDeclinedNote],
  );

  return { ...state, reload, mutate };
}
