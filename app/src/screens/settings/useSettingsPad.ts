import { useCallback, useEffect, useState } from "react";
import { usePadAction } from "../../pad/usePadAction";
import { useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { useFocusMemory } from "../../shell/focusMemory";
import { FOCUSABLE, moveFocus } from "../../shell/spatialNav";
import { rememberRow, rememberedRow } from "./target";

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 40) || "control";

/** Gives every control in the open group a stable focus key from its own label, so focus survives a refresh and each group remembers its row. */
function stamp(group: HTMLElement) {
  const id = group.dataset.group ?? "group";
  const seen = new Map<string, number>();
  for (const el of group.querySelectorAll<HTMLElement>(FOCUSABLE)) {
    if (el.hasAttribute("data-focus-key")) continue;
    const label = el.getAttribute("aria-label") || el.textContent?.trim() || el.id || el.tagName;
    const base = `st:${id}:${slug(label)}`;
    const n = (seen.get(base) ?? 0) + 1;
    seen.set(base, n);
    el.setAttribute("data-focus-key", n === 1 ? base : `${base}-${n}`);
  }
}

const inRows = (el: Element | null) => !!el?.closest(".st-group");
const inGroups = (el: Element | null) => !!el?.closest(".st-nav");

/**
 * Settings on a pad (frame 1r): up and down choose a group in the left list (the group shows as it gets focus), right enters its
 * rows and lands on the row that last had focus in that group, left at the left edge of a row and B go back to the list, and B in
 * the list leaves Settings. Inert outside TV mode. Returns the ref for the page root and whether focus is in a group's rows.
 */
export function useSettingsPad(active: string) {
  const { tv } = useDisplay();
  const shell = useShell();
  const [root, setRoot] = useState<HTMLElement | null>(null);
  const [rows, setRows] = useState(false);

  useEffect(() => {
    if (!tv || !root) return;
    const restamp = () => {
      const group = root.querySelector<HTMLElement>(".st-group");
      if (group) stamp(group);
    };
    restamp();
    const watch = new MutationObserver(restamp);
    watch.observe(root, { childList: true, subtree: true });
    const onFocusIn = (e: FocusEvent) => {
      const el = e.target instanceof HTMLElement ? e.target : null;
      const inside = inRows(el);
      setRows(inside);
      const key = el?.closest<HTMLElement>("[data-focus-key]")?.getAttribute("data-focus-key");
      const group = root.querySelector<HTMLElement>(".st-group")?.dataset.group;
      if (inside && key && group) rememberRow(group, key);
    };
    root.addEventListener("focusin", onFocusIn);
    return () => {
      watch.disconnect();
      root.removeEventListener("focusin", onFocusIn);
    };
  }, [tv, root]);

  const memory = useFocusMemory("settings");
  const ref = useCallback(
    (el: HTMLElement | null) => {
      setRoot(el);
      memory(el);
    },
    [memory],
  );

  const toGroups = () => {
    const item = root?.querySelector<HTMLElement>(`.st-nav-item[data-group="${active}"]`) ?? root?.querySelector<HTMLElement>(".st-nav-item");
    item?.focus();
  };

  const stepGroups = (d: 1 | -1) => () => {
    const here = document.activeElement;
    if (!root || !inGroups(here)) return false;
    const items = Array.from(root.querySelectorAll<HTMLElement>(".st-nav .st-nav-item"));
    const at = items.findIndex((i) => i === here);
    items[Math.min(items.length - 1, Math.max(0, at + d))]?.focus();
    return true;
  };
  usePadAction("pad-up", stepGroups(-1));
  usePadAction("pad-down", stepGroups(1));

  usePadAction("pad-right", () => {
    if (!root || !inGroups(document.activeElement)) return false;
    const group = root.querySelector<HTMLElement>(".st-group");
    if (!group) return true;
    const key = rememberedRow(active);
    const remembered = key ? Array.from(group.querySelectorAll<HTMLElement>("[data-focus-key]")).find((e) => e.getAttribute("data-focus-key") === key) : null;
    (remembered ?? Array.from(group.querySelectorAll<HTMLElement>(FOCUSABLE)).find((e) => !e.closest("[data-pad-skip]")))?.focus();
    return true;
  });

  usePadAction("pad-left", () => {
    const here = document.activeElement;
    if (!root || !inRows(here)) return false;
    const shellRoot = root.closest<HTMLElement>(".m-shell") ?? document.body;
    moveFocus(shellRoot, [-1, 0]);
    if (document.activeElement === here || !inRows(document.activeElement)) {
      if (document.activeElement === here) toGroups();
    }
    return true;
  });

  usePadAction("back", () => {
    const here = document.activeElement;
    if (inRows(here)) {
      toGroups();
      return true;
    }
    if (inGroups(here)) {
      shell.go("tonight");
      return true;
    }
    return false;
  });

  return { attach: ref, rows };
}
