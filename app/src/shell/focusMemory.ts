import { useCallback, useEffect, useRef, useState } from "react";
import { useDisplay } from "./display";
import { DIALOG_SELECTOR } from "./spatialNav";

/** A stable name for a focus stop: where it sits and which game it is, never a DOM index. */
export function focusKey(slot: string, id: string, part?: string): string {
  return part ? `${slot}:${id}:${part}` : `${slot}:${id}`;
}

export const slotOf = (key: string): string => key.split(":")[0] ?? "";

export type Recorded = {
  key: string;
  /** Every focus key on the page in document order when focus landed, including its own. */
  order: ReadonlyArray<string>;
  /** The stop was the page's start target, so a new start target replaces it (so does any stop in its slot when it is marked `data-pad-start="group"`). */
  start: boolean;
};

/**
 * Where focus goes when `gone` has left the page: the nearest neighbour recorded when focus landed, a neighbour in the
 * same slot (row) before any other, the one after before the one before. `present` is what is on the page now.
 */
export function neighbourKey(order: ReadonlyArray<string>, gone: string, present: ReadonlySet<string>): string | null {
  const at = order.indexOf(gone);
  if (at < 0) return null;
  const slot = slotOf(gone);
  const byDistance: string[] = [];
  for (let d = 1; d < order.length; d++) {
    const after = order[at + d];
    const before = order[at - d];
    if (after !== undefined) byDistance.push(after);
    if (before !== undefined) byDistance.push(before);
  }
  const alive = byDistance.filter((k) => present.has(k));
  return alive.find((k) => slotOf(k) === slot) ?? alive[0] ?? null;
}

/** Page memory for the session: page key to the key that last had focus. */
const remembered = new Map<string, string>();

export const rememberedFocus = (page: string): string | undefined => remembered.get(page);
export const forgetFocus = (page?: string) => (page ? remembered.delete(page) : remembered.clear());

const escapeAttr = (key: string) => key.replace(/["\\]/g, "\\$&");

function stops(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>("[data-focus-key]"));
}

function byKey(root: HTMLElement, key: string): HTMLElement | null {
  return root.querySelector<HTMLElement>(`[data-focus-key="${escapeAttr(key)}"]`);
}

function usable(el: HTMLElement | null): el is HTMLElement {
  return !!el && !el.hasAttribute("disabled") && !el.closest("[data-pad-skip]");
}

function nothingFocused(doc: Document): boolean {
  const a = doc.activeElement;
  return !a || a === doc.body || !a.isConnected;
}

const dialogOpen = (doc: Document) => !!doc.querySelector(DIALOG_SELECTOR);

/**
 * Per-page focus memory for TV and controller mode (Phase 13d). Attach the returned ref to the page's root; stops carry
 * `data-focus-key` (see `focusKey`) and the page's start target carries `data-pad-start`. The page
 * - restores the remembered stop when it opens (or the start target the first time), unless something already has focus;
 * - remembers the stop that has focus by key, so a data refresh that re-renders the node never moves focus;
 * - when the focused stop leaves the page, moves focus to its recorded neighbour (or the new start target when the stop was
 *   the start target, as Play becoming Pause is).
 * Inert outside TV mode. Dialogs restore their own previous focus (`useFocusTrap`) and are never disturbed.
 */
export function useFocusMemory(page: string): (el: HTMLElement | null) => void {
  const { tv } = useDisplay();
  const [root, setRoot] = useState<HTMLElement | null>(null);
  const last = useRef<Recorded | null>(null);
  const ref = useCallback((el: HTMLElement | null) => setRoot(el), []);

  useEffect(() => {
    if (!tv || !root) return;
    const doc = root.ownerDocument;
    last.current = null;

    const restore = () => {
      if (!nothingFocused(doc) || dialogOpen(doc)) return;
      const key = remembered.get(page);
      const known = key ? byKey(root, key) : null;
      const target = usable(known) ? known : root.querySelector<HTMLElement>("[data-pad-start]");
      if (!usable(target)) return;
      target.focus({ preventScroll: true });
      target.scrollIntoView?.({ block: "nearest" });
    };

    const onFocusIn = (e: FocusEvent) => {
      const el = e.target instanceof HTMLElement ? e.target.closest<HTMLElement>("[data-focus-key]") : null;
      const key = el?.getAttribute("data-focus-key");
      if (!el || !key) return;
      remembered.set(page, key);
      last.current = { key, order: stops(root).map((s) => s.getAttribute("data-focus-key") ?? ""), start: el.hasAttribute("data-pad-start") };
    };

    const settle = () => {
      if (!nothingFocused(doc)) return;
      if (dialogOpen(doc) || doc.documentElement.getAttribute("data-input") === "pointer") return;
      const rec = last.current;
      if (!rec) {
        restore();
        return;
      }
      const same = byKey(root, rec.key);
      if (usable(same)) {
        same.focus();
        return;
      }
      const start = root.querySelector<HTMLElement>("[data-pad-start]");
      const group = start?.getAttribute("data-pad-start") === "group" && slotOf(rec.key) === slotOf(start.getAttribute("data-focus-key") ?? "");
      if (usable(start) && (rec.start || group)) {
        start.focus();
        return;
      }
      const present = new Set(stops(root).filter(usable).map((s) => s.getAttribute("data-focus-key") ?? ""));
      const next = neighbourKey(rec.order, rec.key, present);
      const target = next ? byKey(root, next) : null;
      (usable(target) ? target : root.querySelector<HTMLElement>("[data-pad-start]"))?.focus();
    };

    root.addEventListener("focusin", onFocusIn);
    restore();
    const watch = new MutationObserver(() => settle());
    watch.observe(root, { childList: true, subtree: true });
    watch.observe(doc.body, { childList: true });
    return () => {
      root.removeEventListener("focusin", onFocusIn);
      watch.disconnect();
    };
  }, [tv, root, page]);

  return ref;
}
