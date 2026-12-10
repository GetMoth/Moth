import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { SettingsChange } from "../../bindings/SettingsChange";
import type { SettingsView } from "../../bindings/SettingsView";
import { useShell } from "../../shell/context";
import { usePrefs } from "../../shell/prefs";
import { VIEW_KEYS, cachedView, rememberView } from "../../shell/viewCache";
import { messageOf, useUndoable } from "../../shell/useUndoable";

export type SettingsData = {
  view: SettingsView | null;
  error: string | null;
  /** Runs a Settings change: the new view, Rust's toast and an Undo. */
  change: (run: () => Promise<SettingsChange>) => Promise<boolean>;
  reload: () => void;
};

export function useSettings(): SettingsData {
  const api = useApi();
  const undoable = useUndoable();
  const { revision } = useShell();
  const { setPrefs } = usePrefs();
  const [view, setView] = useState<SettingsView | null>(() => cachedView<SettingsView>(api, VIEW_KEYS.settings)?.view ?? null);
  const [error, setError] = useState<string | null>(null);
  const [tick, setTick] = useState(0);

  const issued = useRef(0);
  const applied = useRef(0);

  useEffect(() => {
    let live = true;
    const id = ++issued.current;
    api.getSettingsView().then(
      (v) => {
        if (!live || id < applied.current) return;
        applied.current = id;
        rememberView(api, VIEW_KEYS.settings, v);
        setView(v);
        setError(null);
        setPrefs(v.display);
      },
      (e: unknown) => live && id >= applied.current && setError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api, revision, tick, setPrefs]);

  const change = useCallback(
    async (run: () => Promise<SettingsChange>) => {
      const done = await undoable(run);
      if (!done) return false;
      applied.current = ++issued.current;
      rememberView(api, VIEW_KEYS.settings, done.view);
      setView(done.view);
      setPrefs(done.view.display);
      return true;
    },
    [api, undoable, setPrefs],
  );
  const reload = useCallback(() => setTick((t) => t + 1), []);
  return { view, error, change, reload };
}
