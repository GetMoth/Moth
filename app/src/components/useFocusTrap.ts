import { useEffect, useRef, useState, type RefObject } from "react";

const FOCUSABLE = 'a[href]:not([tabindex="-1"]), button:not([disabled]):not([tabindex="-1"]), summary:not([tabindex="-1"]), input:not([disabled]):not([type="hidden"]):not([tabindex="-1"]), select:not([disabled]):not([tabindex="-1"]), textarea:not([disabled]):not([tabindex="-1"]), [tabindex]:not([tabindex="-1"])';

function wrapTarget(list: HTMLElement[], active: Element | null, root: HTMLElement, backwards: boolean): HTMLElement | null {
  const first = list[0]!;
  const last = list[list.length - 1]!;
  const edge = backwards ? first : last;
  if (active === root) return backwards ? last : first;
  if (active !== edge && root.contains(active)) return null;
  return backwards ? last : first;
}

function shown(el: HTMLElement): boolean {
  if (el.closest("[hidden]")) return false;
  const style = getComputedStyle(el);
  return style.display !== "none" && style.visibility !== "hidden";
}

/** Open traps, oldest first: the newest of the highest rank answers Escape and Tab, so a dialog over a sheet leaves the sheet open even when the sheet opened second. */
type Trap = { rank: number; root: HTMLElement };
const OPEN: Trap[] = [];
const top = () => OPEN.reduce<Trap | undefined>((a, t) => (!a || t.rank >= a.rank ? t : a), undefined);

export function useFocusTrap(ref: RefObject<HTMLElement | null>, onEscape: () => void, rank = 1) {
  const escape = useRef(onEscape);
  /** Read while rendering, before the commit: a child with `autoFocus` takes focus first, so when focus is already inside the trap this is the opener that gets it back. */
  const [opener] = useState(() => (typeof document !== "undefined" && document.activeElement instanceof HTMLElement ? document.activeElement : null));
  useEffect(() => {
    escape.current = onEscape;
  });

  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    const token: Trap = { rank, root };
    OPEN.push(token);
    const under = top() !== token;
    const active = document.activeElement;
    const previous = active instanceof HTMLElement && !root.contains(active) ? active : opener;
    const items = () => Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(shown);
    const field = root.querySelector<HTMLElement>('.dialog-body input:not([type="hidden"]):not([readonly]):not([disabled]):not([data-no-autofocus])');
    const likely = () => {
      if (!document.querySelector('[data-tv="1"]')) return null;
      const start = root.querySelector<HTMLElement>("[data-pad-start]");
      return start ?? root.querySelector<HTMLElement>(".dialog-actions .btn-primary:not([disabled])") ?? root.querySelector<HTMLElement>(".dialog-body :is(button, a[href], [tabindex]):not([disabled]):not([tabindex=\"-1\"])");
    };
    if (!under && !(active instanceof HTMLElement && active !== root && root.contains(active))) (field ?? likely() ?? items().find((el) => !el.hasAttribute("data-no-autofocus")) ?? root).focus();

    const onKey = (e: KeyboardEvent) => {
      if (top() !== token) return;
      if (e.key === "Escape" && !e.isComposing && e.keyCode !== 229) {
        e.stopImmediatePropagation();
        escape.current();
        return;
      }
      if (e.key !== "Tab") return;
      const list = items();
      if (list.length === 0) {
        e.preventDefault();
        root.focus();
        return;
      }
      const edge = wrapTarget(list, document.activeElement, root, e.shiftKey);
      if (!edge) return;
      e.preventDefault();
      edge.focus();
    };

    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      OPEN.splice(OPEN.indexOf(token), 1);
      const next = top();
      if (next && !(previous && next.root.contains(previous))) next.root.focus();
      else previous?.focus();
    };
  }, [ref, opener, rank]);
}
