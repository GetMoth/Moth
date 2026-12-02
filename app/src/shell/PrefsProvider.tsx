import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { DisplayPrefs } from "../bindings/DisplayPrefs";
import { trackAway } from "../fx/away";
import { useBatteryPower } from "../fx/battery";
import { resetStored, startGovernor } from "../fx/governor";
import { DEFAULT_PREFS, PrefsContext, applyDisplayPrefs } from "./prefs";

const same = (a: DisplayPrefs, b: DisplayPrefs) => JSON.stringify(a) === JSON.stringify(b);

/** Holds the display settings and keeps `<html>` in step with them; Settings calls `setPrefs` on every change. */
export function PrefsProvider({ initial = DEFAULT_PREFS, children }: { initial?: DisplayPrefs; children: ReactNode }) {
  const [prefs, set] = useState(initial);
  const setPrefs = useCallback((next: DisplayPrefs) => set((cur) => (same(cur, next) ? cur : next)), []);
  useLayoutEffect(() => applyDisplayPrefs(prefs), [prefs]);
  // Effects on Auto: the governor measures frames and sets data-perf itself (Phase 12f).
  const auto = prefs.effects === "auto";
  const wasAuto = useRef(auto);
  useEffect(() => {
    if (!auto) {
      wasAuto.current = false;
      return undefined;
    }
    if (!wasAuto.current) resetStored();
    wasAuto.current = true;
    return startGovernor((tier) => document.documentElement.setAttribute("data-perf", tier));
  }, [auto]);
  useEffect(() => trackAway(), []);
  useBatteryPower(prefs.effects);
  const value = useMemo(() => ({ prefs, setPrefs }), [prefs, setPrefs]);
  return <PrefsContext.Provider value={value}>{children}</PrefsContext.Provider>;
}
