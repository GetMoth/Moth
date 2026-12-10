import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { YearQuery } from "../../bindings/YearQuery";
import type { YearSessionEdit } from "../../bindings/YearSessionEdit";
import type { YearView } from "../../bindings/YearView";
import { useShell } from "../../shell/context";
import { useLayout } from "../../shell/layoutContext";
import { VIEW_KEYS, cachedView, rememberView, sameView } from "../../shell/viewCache";
import { messageOf, useUndoable } from "../../shell/useUndoable";

/** Year opens on This month (Nenad, 2026-10-15); This year and All time are one click away. */
export const DEFAULT_QUERY: YearQuery = { window: "month", month: 0, chapter: null, chapter_year: null, week: 0 };

export const PHONE_QUERY: YearQuery = { ...DEFAULT_QUERY, window: "year" };
export const defaultQueryFor = (mobile: boolean) => (mobile ? PHONE_QUERY : DEFAULT_QUERY);

export const sameQuery = (a: YearQuery, b: YearQuery) =>
  a.window === b.window && a.month === b.month && a.chapter === b.chapter && a.chapter_year === b.chapter_year && a.week === b.week;

export type YearData = {
  view: YearView | null;
  error: string | null;
  query: YearQuery;
  patch: (p: Partial<YearQuery>) => void;
  reset: () => void;
  retry: () => void;
  edit: (edit: YearSessionEdit) => Promise<boolean>;
};

/** Newest response wins; a session edit applies the view it returns and toasts with Undo. */
export function useYearData(): YearData {
  const api = useApi();
  const undoable = useUndoable();
  const { revision } = useShell();
  const { mobile } = useLayout();
  const start = defaultQueryFor(mobile);
  const [attempt, setAttempt] = useState(0);
  const [query, setQuery] = useState<YearQuery>(start);
  const [state, setState] = useState<{ view: YearView | null; error: string | null; key: string }>(() => ({ view: cachedView<YearView>(api, VIEW_KEYS.year(start))?.view ?? null, error: null, key: VIEW_KEYS.year(start) }));
  const issued = useRef(0);
  const applied = useRef(0);

  useEffect(() => {
    const id = ++issued.current;
    const key = VIEW_KEYS.year(query);
    api.getYearView(query).then(
      (view) => {
        if (id < applied.current) return;
        applied.current = id;
        rememberView(api, key, view);
        setState((s) => (s.error === null && s.key === key && sameView(s.view, view) ? s : { view, error: null, key }));
      },
      (e: unknown) => {
        if (id < applied.current) return;
        applied.current = id;
        setState((s) => (s.view && s.key === key ? s : { view: null, error: messageOf(e), key }));
      },
    );
  }, [api, query, revision, attempt]);

  const patch = useCallback((p: Partial<YearQuery>) => setQuery((q) => ({ ...q, ...p })), []);

  const reset = useCallback(() => setQuery(start), [start]);
  const retry = useCallback(() => {
    setState((s) => ({ ...s, error: null }));
    setAttempt((n) => n + 1);
  }, []);

  const edit = useCallback(
    async (change: YearSessionEdit) => {
      const done = await undoable(() => api.editYearSession(change, query));
      if (done) {
        applied.current = ++issued.current;
        rememberView(api, VIEW_KEYS.year(query), done.view);
        setState({ view: done.view, error: null, key: VIEW_KEYS.year(query) });
      }
      return done !== null;
    },
    [api, query, undoable],
  );

  const key = VIEW_KEYS.year(query);
  const view = state.key === key ? state.view : (cachedView<YearView>(api, key)?.view ?? state.view);
  return { view, error: state.error, query, patch, reset, retry, edit };
}
