import { useCallback, useEffect, useRef, type RefObject } from "react";
import { usePadAction, usePadTabs } from "../../pad/usePadAction";
import { ARROWS } from "../../shell/tv";
import { locate, pageJump, rowStart, step, type NavRow } from "./shelfNav";

type Rows = { rows: NavRow[]; ids: string[]; els: HTMLElement[] };

function readRows(root: HTMLElement): Rows {
  const els = Array.from(root.querySelectorAll<HTMLElement>("[data-nav-row]"));
  const rows = els.map((el) => ({
    keys: Array.from(el.querySelectorAll<HTMLElement>("[data-focus-key]")).map((k) => k.getAttribute("data-focus-key") ?? ""),
    columns: el.dataset.columns ? Number(el.dataset.columns) : null,
  }));
  return { rows, ids: els.map((el) => el.dataset.navRow ?? ""), els };
}

const reduced = () => document.documentElement.getAttribute("data-motion") === "reduce" || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;

function focusKey(root: HTMLElement, key: string | undefined): HTMLElement | null {
  const el = Array.from(root.querySelectorAll<HTMLElement>("[data-focus-key]")).find((e) => e.getAttribute("data-focus-key") === key) ?? null;
  el?.focus();
  return el;
}

/**
 * The Library on the D-pad (frame 1e, 1f): ← → along a shelf with the row scrolling so focus stays in the second slot, ↑ ↓ between
 * shelves landing on the same slot, LT / RT a whole shelf (a page in the grid). The moves are computed from the focus keys in the
 * document (`shelfNav`), never from layout, and the keyboard arrows take the same path. Anything it does not own (the bar above,
 * the header buttons) falls through to spatial movement.
 */
export function useShelfPad(rootRef: RefObject<HTMLElement | null>, enabled: boolean, onEnd: () => boolean) {
  const starts = useRef(new Map<string, number>());

  const model = useCallback(() => {
    const root = rootRef.current;
    if (!root) return null;
    const read = readRows(root);
    const active = document.activeElement?.getAttribute("data-focus-key");
    const at = locate(read.rows, active);
    return at ? { root, read, at } : null;
  }, [rootRef]);

  const startOfRow = useCallback((read: Rows) => (row: number) => starts.current.get(read.ids[row] ?? "") ?? 0, []);

  const navigate = useCallback(
    (dir: "left" | "right" | "up" | "down"): boolean => {
      const m = model();
      if (!m) return false;
      const res = step(m.read.rows, m.at, dir, startOfRow(m.read));
      if (res === "top") return false;
      if (res === "end") return onEnd();
      if (res !== "stay") focusKey(m.root, m.read.rows[res.row]?.keys[res.index]);
      return true;
    },
    [model, startOfRow, onEnd],
  );

  const jump = useCallback(
    (d: 1 | -1): boolean => {
      const m = model();
      if (!m) return false;
      const to = pageJump(m.read.rows, m.at, d, startOfRow(m.read));
      if (to) focusKey(m.root, m.read.rows[to.row]?.keys[to.index]);
      return true;
    },
    [model, startOfRow],
  );

  usePadAction("pad-left", () => navigate("left"), { enabled });
  usePadAction("pad-right", () => navigate("right"), { enabled });
  usePadAction("pad-up", () => navigate("up"), { enabled });
  usePadAction("pad-down", () => navigate("down"), { enabled });
  usePadTabs(jump, enabled);

  useEffect(() => {
    const root = rootRef.current;
    if (!enabled || !root) return;
    const onKey = (e: KeyboardEvent) => {
      const dir = ARROWS[e.key];
      if (!dir || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
      const name = dir[0] < 0 ? "left" : dir[0] > 0 ? "right" : dir[1] < 0 ? "up" : "down";
      if (navigate(name)) e.preventDefault();
    };
    const onFocusIn = (e: FocusEvent) => {
      const target = e.target instanceof HTMLElement ? e.target : null;
      const key = target?.getAttribute("data-focus-key");
      const rowEl = target?.closest<HTMLElement>("[data-nav-row]");
      if (!target || !key || !rowEl || rowEl.dataset.columns) return;
      const items = Array.from(rowEl.querySelectorAll<HTMLElement>("[data-focus-key]"));
      const index = items.findIndex((i) => i === target);
      if (index < 0) return;
      const lead = items[rowStart(index)];
      starts.current.set(rowEl.dataset.navRow ?? "", rowStart(index));
      const left = lead && items[0] ? lead.offsetLeft - items[0].offsetLeft : 0;
      if (typeof rowEl.scrollTo === "function") rowEl.scrollTo({ left, behavior: reduced() ? "auto" : "smooth" });
      else rowEl.scrollLeft = left;
    };
    root.addEventListener("keydown", onKey);
    root.addEventListener("focusin", onFocusIn);
    return () => {
      root.removeEventListener("keydown", onKey);
      root.removeEventListener("focusin", onFocusIn);
    };
  }, [rootRef, enabled, navigate]);

  return { navigate, jump, starts };
}
