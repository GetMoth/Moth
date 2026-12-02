import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import { messageOf } from "../../api/errors";
import type { SyncView } from "../../bindings/SyncView";
import { useShell } from "../../shell/context";

export type SyncSetup = ReturnType<typeof useSyncSetup>;

/** What the Sync screen's Drive, computer and key rows share: the view, one busy flag and one note. */
export function useSyncSetup() {
  const api = useApi();
  const [view, setView] = useState<SyncView | null>(null);
  const [note, setNote] = useState<{ text: string; bad: boolean } | null>(null);
  const [busy, setBusy] = useState(false);

  const { revision } = useShell();
  const issued = useRef(0);
  const applied = useRef(0);
  const take = useCallback((id: number, v: SyncView) => {
    if (id < applied.current) return false;
    applied.current = id;
    setView(v);
    return true;
  }, []);
  useEffect(() => {
    let live = true;
    const id = ++issued.current;
    api.getSyncView().then(
      (v) => live && take(id, v),
      (e: unknown) => live && id >= applied.current && setNote({ text: messageOf(e), bad: true }),
    );
    return () => {
      live = false;
    };
  }, [api, revision, take]);

  const run = async <T,>(job: () => Promise<T>): Promise<T | undefined> => {
    setBusy(true);
    setNote(null);
    try {
      return await job();
    } catch (e) {
      setNote({ text: messageOf(e), bad: true });
      return undefined;
    } finally {
      setBusy(false);
    }
  };
  const apply = (job: () => Promise<SyncView>) =>
    run(job).then((v) => {
      if (v) take(++issued.current, v);
      return !!v;
    });
  return { view, note, busy, run, apply };
}
