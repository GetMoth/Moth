import { useCallback, useMemo, useState } from "react";
import type { UpNextItem } from "../../bindings/UpNextItem";
import { usePadAction } from "../../pad/usePadAction";

/** `appid` one place along (-1 earlier, 1 later), stopping at the ends. */
export function carry(order: ReadonlyArray<string>, appid: string, d: 1 | -1): string[] {
  const from = order.indexOf(appid);
  const to = from + d;
  if (from < 0 || to < 0 || to >= order.length) return [...order];
  const next = [...order];
  next.splice(from, 1);
  next.splice(to, 0, appid);
  return next;
}

/** The items in `order`, numbered from 1 again; ids in `order` that are not there are skipped, items not in `order` go last. */
export function inOrder(items: ReadonlyArray<UpNextItem>, order: ReadonlyArray<string>): UpNextItem[] {
  const byId = new Map(items.map((i) => [i.appid, i]));
  const seen = new Set<string>();
  const out: UpNextItem[] = [];
  for (const id of order) {
    const item = byId.get(id);
    if (item && !seen.has(id)) {
      seen.add(id);
      out.push(item);
    }
  }
  for (const item of items) if (!seen.has(item.appid)) out.push(item);
  return out.map((item, i) => (item.position === i + 1 ? item : { ...item, position: i + 1 }));
}

export type MoveState = { appid: string; original: string[]; order: string[] };

export type MoveMode = {
  active: boolean;
  appid: string | null;
  /** The queue as the person sees it now: the carried order while carrying or saving. */
  items: ReadonlyArray<UpNextItem>;
  start: (appid: string) => void;
  shift: (d: 1 | -1) => void;
  drop: () => void;
  cancel: () => void;
};

/**
 * Move mode on Up next (frame 1b): the D-pad carries the focused cover, A drops it, B puts everything back. Nothing is saved
 * until the drop, and the dropped order stays on screen until the save answers.
 */
export function useMoveMode(items: ReadonlyArray<UpNextItem>, commit: (appid: string, toIndex: number) => Promise<unknown>): MoveMode {
  const [state, setState] = useState<MoveState | null>(null);
  const [saving, setSaving] = useState<string[] | null>(null);
  const active = state !== null;

  const start = useCallback(
    (appid: string) => {
      const ids = items.map((i) => i.appid);
      if (ids.length > 1 && ids.includes(appid)) setState({ appid, original: ids, order: ids });
    },
    [items],
  );
  const shift = useCallback((d: 1 | -1) => setState((s) => (s ? { ...s, order: carry(s.order, s.appid, d) } : s)), []);
  const cancel = useCallback(() => setState(null), []);
  const drop = useCallback(() => {
    if (!state) return;
    const to = state.order.indexOf(state.appid);
    setState(null);
    if (to === state.original.indexOf(state.appid)) return;
    setSaving(state.order);
    void commit(state.appid, to).finally(() => setSaving(null));
  }, [state, commit]);

  const across = (d: 1 | -1) => () => (shift(getComputedStyle(document.documentElement).direction === "rtl" ? (-d as 1 | -1) : d), true);
  usePadAction("pad-left", across(-1), { enabled: active });
  usePadAction("pad-right", across(1), { enabled: active });
  usePadAction("pad-up", () => true, { enabled: active });
  usePadAction("pad-down", () => true, { enabled: active });
  usePadAction("back", () => (cancel(), true), { enabled: active });

  const shown = useMemo(() => inOrder(items, state?.order ?? saving ?? []), [items, state, saving]);
  return { active, appid: state?.appid ?? null, items: state || saving ? shown : items, start, shift, drop, cancel };
}
