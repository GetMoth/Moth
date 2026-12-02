import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { NightsView } from "../../bindings/NightsView";
import type { YearSessionEdit } from "../../bindings/YearSessionEdit";
import { useShell } from "../../shell/context";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import { VIEW_KEYS, cachedView, rememberView, sameView } from "../../shell/viewCache";

export type NightsData = {
  view: NightsView | null;
  error: string | null;
  week: number;
  setWeek: (week: number) => void;
  edit: (edit: YearSessionEdit) => Promise<boolean>;
};

/** Last 7 nights and this week's palette for Tonight; newest response wins, an edit refetches the week. */
export function useNightsData(): NightsData {
  const api = useApi();
  const undoable = useUndoable();
  const { revision } = useShell();
  const [week, setWeek] = useState(0);
  const [state, setState] = useState<{ view: NightsView | null; error: string | null; week: number }>(() => ({ view: cachedView<NightsView>(api, VIEW_KEYS.nights(0))?.view ?? null, error: null, week: 0 }));
  const issued = useRef(0);
  const applied = useRef(0);

  const load = useCallback(
    (at: number) => {
      const id = ++issued.current;
      return api.getNightsView(at).then(
        (view) => {
          if (id < applied.current) return;
          applied.current = id;
          rememberView(api, VIEW_KEYS.nights(at), view);
          setState((s) => (s.error === null && s.week === at && sameView(s.view, view) ? s : { view, error: null, week: at }));
        },
        (e: unknown) => {
          if (id < applied.current) return;
          applied.current = id;
          setState((s) => (s.view && s.week === at ? s : { view: null, error: messageOf(e), week: at }));
        },
      );
    },
    [api],
  );

  useEffect(() => {
    void load(week);
  }, [load, week, revision]);

  const edit = useCallback(
    async (change: YearSessionEdit) => {
      const done = await undoable(() => api.editYearSession(change, { week }));
      if (done) await load(week);
      return done !== null;
    },
    [api, load, undoable, week],
  );

  const view = state.week === week ? state.view : (cachedView<NightsView>(api, VIEW_KEYS.nights(week))?.view ?? state.view);
  return { view, error: state.error, week, setWeek, edit };
}
