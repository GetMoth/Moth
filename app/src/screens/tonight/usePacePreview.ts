import { useCallback, useEffect, useRef, useState } from "react";
import type { PlanView } from "../../bindings/PlanView";

type Draft = { from: PlanView; hours: number; view: PlanView | null };

export type PacePreview = { plan: PlanView; hours: number; drag: (hours: number) => void; commit: (hours: number) => void };

export function usePacePreview(plan: PlanView, load: (hours: number, lanes: number) => Promise<PlanView>, save: (hours: number) => unknown): PacePreview {
  const [draft, setDraft] = useState<Draft | null>(null);
  const live = draft?.from === plan ? draft : null;
  const state = useRef({ plan, load, save, want: null as number | null, busy: false });
  useEffect(() => {
    Object.assign(state.current, { plan, load, save });
  });
  const pump = useCallback(async () => {
    const s = state.current;
    if (s.busy) return;
    s.busy = true;
    while (s.want !== null) {
      const hours = s.want;
      const from = s.plan;
      s.want = null;
      try {
        const view = await s.load(hours, from.lanes);
        setDraft((d) => (d?.from === from && d.hours === hours ? { ...d, view } : d));
      } catch {
        setDraft((d) => (d?.from === from && d.hours === hours ? null : d));
      }
    }
    s.busy = false;
  }, []);
  const drag = useCallback(
    (hours: number) => {
      const s = state.current;
      setDraft((d) => ({ from: s.plan, hours, view: d?.from === s.plan ? d.view : null }));
      s.want = hours;
      void pump();
    },
    [pump],
  );
  const commit = useCallback((hours: number) => {
    const s = state.current;
    const from = s.plan;
    s.want = null;
    if (hours === from.weekly_hours) return setDraft(null);
    setDraft((d) => ({ from, hours, view: d?.from === from && d.hours === hours ? d.view : null }));
    void Promise.resolve(s.save(hours)).finally(() => setDraft((d) => (d?.from === from ? null : d)));
  }, []);
  return { plan: live?.view ?? plan, hours: live?.hours ?? plan.weekly_hours, drag, commit };
}
