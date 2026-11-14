import { useState, type RefObject } from "react";
import { usePadAction, usePadTabs } from "../pad/usePadAction";

export type ArrangeActions = {
  root: RefObject<HTMLDivElement | null>;
  enabled: boolean;
  shown: () => string[];
  move: (id: string, to: number) => void;
  width: (id: string, step: 1 | -1) => void;
  height: (id: string, step: 1 | -1) => void;
  snapshot: () => () => void;
  reset: () => void;
};

const panelOf = (root: HTMLElement | null, id: string) => root?.querySelector<HTMLElement>(`:scope > [data-panel="${CSS.escape(id)}"]`) ?? null;

function neighbour(root: HTMLElement | null, list: string[], id: string, dir: -1 | 1) {
  const here = panelOf(root, id)?.getBoundingClientRect();
  if (!here) return -1;
  let best = -1;
  let score = Infinity;
  list.forEach((other, i) => {
    if (other === id) return;
    const box = panelOf(root, other)?.getBoundingClientRect();
    if (!box) return;
    const gap = dir < 0 ? here.top - box.bottom : box.top - here.bottom;
    if (gap < -1) return;
    const cost = gap * 4 + Math.abs(box.left - here.left);
    if (cost < score) {
      score = cost;
      best = i;
    }
  });
  return best;
}

/** On TV, X picks up the focused panel: the D-pad moves it, LB and RB change its width, LT and RT its height, Y resets the tab, A keeps the change and B undoes it. */
export function usePanelArrange({ root, enabled, shown, move, width, height, snapshot, reset }: ArrangeActions) {
  const [held, setHeld] = useState<{ id: string; undo: () => void } | null>(null);
  const on = !!held;
  const id = held?.id ?? "";
  const mark = (panel: string, value: boolean) => {
    const el = panelOf(root.current, panel);
    if (!el) return;
    if (value) el.dataset.arranging = "true";
    else delete el.dataset.arranging;
  };
  const finish = () => {
    if (!held) return;
    mark(held.id, false);
    setHeld(null);
  };
  const step = (dir: -1 | 1) => () => {
    const list = shown();
    move(id, list.indexOf(id) + dir);
    requestAnimationFrame(() => panelOf(root.current, id)?.scrollIntoView?.({ block: "nearest" }));
    return true;
  };
  const vertical = (dir: -1 | 1) => () => {
    const list = shown();
    const to = neighbour(root.current, list, id, dir);
    if (to >= 0) move(id, to);
    requestAnimationFrame(() => panelOf(root.current, id)?.scrollIntoView?.({ block: "nearest" }));
    return true;
  };
  usePadAction(
    "pad-x",
    () => {
      const active = document.activeElement;
      const panel = active?.closest<HTMLElement>("[data-panel]");
      if (!panel || panel.parentElement !== root.current || panel.dataset.open === "true") return false;
      const picked = panel.dataset.panel ?? "";
      mark(picked, true);
      setHeld({ id: picked, undo: snapshot() });
      return true;
    },
    { enabled: enabled && !on, first: true },
  );
  const opts = { enabled: on, first: true };
  usePadAction("pad-left", step(-1), opts);
  usePadAction("pad-right", step(1), opts);
  usePadAction("pad-up", vertical(-1), opts);
  usePadAction("pad-down", vertical(1), opts);
  usePadAction("pad-lb", () => (width(id, -1), true), opts);
  usePadAction("pad-rb", () => (width(id, 1), true), opts);
  usePadAction("pad-x", () => true, opts);
  usePadAction("pad-y", () => (reset(), true), opts);
  usePadAction(
    "back",
    () => {
      held?.undo();
      finish();
      return true;
    },
    opts,
  );
  usePadTabs((d) => (height(id, d), true), on);
  return { arranging: on, finish };
}
