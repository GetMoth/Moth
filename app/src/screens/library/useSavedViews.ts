import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../../api/context";
import type { SavedView } from "../../bindings/SavedView";
import type { SavedViewsChange } from "../../bindings/SavedViewsChange";
import type { SavedViewsView } from "../../bindings/SavedViewsView";
import type { ViewMode } from "../../bindings/ViewMode";
import { useShell } from "../../shell/context";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import { useToast } from "../../components/toast-context";
import type { Filters } from "./filtering";

export type Current = { filters: Filters; sort: string; mode: ViewMode };

const sameList = (a: ReadonlyArray<string>, b: ReadonlyArray<string>) => a.length === b.length && [...a].sort().join("\u0000") === [...b].sort().join("\u0000");

/** Whether the Library shows exactly what a view keeps. */
export function sameAs(view: SavedView, now: Current): boolean {
  const f = view.filters;
  const g = now.filters;
  return (
    view.sort === now.sort &&
    view.mode === now.mode &&
    f.query.trim() === g.query.trim() &&
    sameList(f.statuses, g.statuses) &&
    sameList(f.shelves, g.shelves) &&
    sameList(f.times, g.times) &&
    sameList(f.stores, g.stores) &&
    sameList(f.platforms, g.platforms) &&
    sameList(f.genres, g.genres) &&
    sameList(f.features, g.features)
  );
}

/** How many filters are chosen, for "Keeps your 2 filters and the sort". */
export const filterCount = (f: Filters) => f.statuses.length + f.shelves.length + f.times.length + f.stores.length + f.platforms.length + f.genres.length + f.features.length + (f.query.trim() ? 1 : 0);

export function keepsLabel(views: SavedViewsView, n: number): string {
  return n === 0 ? views.keeps_none : n === 1 ? views.keeps_one : views.keeps_many.replace("{n}", String(n));
}

/** The person's saved views, refetched with the shell, and the changes that come back with an undo. */
export function useSavedViews() {
  const api = useApi();
  const { revision } = useShell();
  const undoable = useUndoable();
  const toast = useToast();
  const [views, setViews] = useState<SavedViewsView | null>(null);
  const [active, setActive] = useState<string | null>(null);
  const ordering = useRef(0);

  useEffect(() => {
    let live = true;
    api.getSavedViews().then((v) => live && setViews(v), () => undefined);
    return () => {
      live = false;
    };
  }, [api, revision]);

  const run = useCallback(
    async (call: () => Promise<SavedViewsChange>, onError?: (message: string) => void) => {
      const done = await undoable(call, undefined, onError);
      if (done) setViews(done.view);
      return done;
    },
    [undoable],
  );

  return useMemo(
    () => ({
      views,
      active,
      setActive,
      save: async (name: string, now: Current, onError: (m: string) => void) => {
        const done = await run(() => api.saveView(name, now.sort, now.mode, now.filters), onError);
        const made = done?.view.views.find((v) => v.name.toLowerCase() === name.trim().toLowerCase());
        if (made) setActive(made.id);
        return !!done;
      },
      update: (id: string, now: Current) => void run(() => api.updateView(id, now.sort, now.mode, now.filters)),
      rename: async (id: string, name: string, onError: (m: string) => void) => !!(await run(() => api.renameView(id, name), onError)),
      remove: (id: string) => {
        if (active === id) setActive(null);
        void run(() => api.deleteView(id));
      },
      order: (ids: string[]) => {
        const mine = ++ordering.current;
        const before = views;
        setViews((v) => (v ? { ...v, views: ids.map((id) => v.views.find((x) => x.id === id)).filter((x): x is SavedView => !!x) } : v));
        void api.orderViews(ids).then(
          (d) => {
            if (mine === ordering.current) setViews(d.view);
          },
          (e: unknown) => {
            if (mine === ordering.current) setViews(before);
            toast(messageOf(e));
          },
        );
      },
    }),
    [api, run, views, active, toast],
  );
}

export type SavedViewsState = ReturnType<typeof useSavedViews>;
