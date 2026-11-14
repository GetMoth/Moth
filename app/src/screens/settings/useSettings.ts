import { useCallback, useEffect, useState } from "react";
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

  useEffect(() => {
    let live = true;
    api.getSettingsView().then(
      (v) => {
        if (!live) return;
        rememberView(api, VIEW_KEYS.settings, v);
        setView(v);
        setError(null);
        setPrefs(v.display);
      },
      (e: unknown) => live && setError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api, revision, tick, setPrefs]);

  const change = useCallback(
    async (run: () => Promise<SettingsChange>) => {
      const done = await undoable(run);
      if (!done) return false;
      rememberView(api, VIEW_KEYS.settings, done.view);
      setView(done.view);
      setPrefs(done.view.display);
      return true;
    },
    [api, undoable, setPrefs],
  );
  return { view, error, change, reload: () => setTick((t) => t + 1) };
}
