import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import "../styles/panels.css";
import { promptsFor } from "../pad/prompts";
import { usePrompts } from "../pad/usePrompts";
import { GridContext } from "./panelContext";
import { usePanelArrange } from "./usePanelArrange";
import { t } from "../i18n/t";

const KEY = "moth-v24-panels";
const FLIP_MS = 280;
const OPEN_COLS = 8;
const DRAG_FROM = 6;
const HOLD_MS = 380;
const TOUCH_SLOP = 10;
const MIN_COLS = 3;
const MIN_PX = 280;
const GAP = 16;
const NARROW_BELOW = 560;

type Saved = { ord: Record<string, string[]> };

function load(): Saved {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "null") as { ord?: unknown } | null;
    const ord = raw?.ord && typeof raw.ord === "object" ? raw.ord : {};
    return {
      ord: Object.fromEntries(
        Object.entries(ord).filter(([, v]) => Array.isArray(v) && v.every((x) => typeof x === "string")) as [string, string[]][],
      ),
    };
  } catch {
    return { ord: {} };
  }
}

const BASE: Record<"xl" | "wide" | "mid" | "narrow", [number, number, number]> =
  { xl: [3, 4, 6], wide: [4, 6, 12], mid: [6, 12, 12], narrow: [12, 12, 12] };

/** Picks each panel's span from its size tier, then packs rows. An opened panel keeps its wider span and the next panel moves up beside it when it fits. Every row always fills all twelve columns: what it has left goes to its panels that were not opened, or else to its last panel. */
function pack(els: HTMLElement[], width: number) {
  const tier =
    width && width < NARROW_BELOW
      ? "narrow"
      : width && width < 960
        ? "mid"
        : width >= 1800
          ? "xl"
          : ("wide" as const);
  const [s, m, l] = BASE[tier];
  els[0]?.parentElement?.setAttribute("data-tier", tier);
  const floor = width
    ? Math.max(MIN_COLS, Math.ceil((MIN_PX + GAP) / ((width - 11 * GAP) / 12 + GAP)))
    : MIN_COLS;
  const own = (el: HTMLElement) =>
    el.dataset.open === "true" && (tier === "wide" || tier === "xl") && el.dataset.size !== "l" ? OPEN_COLS : undefined;
  const base = (el: HTMLElement) =>
    own(el) ?? (el.dataset.open === "true" || tier === "narrow" ? 12 : el.dataset.size === "s" ? s : el.dataset.size === "m" ? m : l);
  const ordered = [...els].sort((a, b) => Number(a.style.order) - Number(b.style.order));
  let row: { el: HTMLElement; span: number }[] = [];
  let used = 0;
  const flush = () => {
    const takers = row.filter((r) => !own(r.el));
    const extra = takers.length ? Math.floor((12 - used) / takers.length) : 0;
    const last = takers[takers.length - 1];
    row.forEach((r) => {
      const gets = takers.length
        ? takers.includes(r)
          ? extra + (r === last ? 12 - used - extra * takers.length : 0)
          : 0
        : r === row[row.length - 1]
          ? 12 - used
          : 0;
      r.el.style.setProperty("--fill", String(r.span + gets));
    });
    row = [];
    used = 0;
  };
  for (const el of ordered) {
    let span = base(el);
    if (own(el) && used < 12 && span > 12 - used) {
      let short = span - (12 - used);
      for (const r of [...row].reverse()) {
        if (own(r.el)) continue;
        const give = Math.min(short, Math.max(0, r.span - floor));
        r.span -= give;
        used -= give;
        short -= give;
      }
    }
    const room = 12 - used;
    if (span > room) {
      const beside = !own(el) && room >= floor && row.length > 0 && row.every((r) => own(r.el));
      if (beside) span = room;
      else flush();
    }
    row.push({ el, span });
    used += span;
  }
  flush();
}

function save(all: Saved) {
  try {
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    /* private window or blocked storage: the order simply isn't remembered */
  }
}

/** One tab's twelve-column panel grid: widths follow each panel's size and the row it lands in, click a panel title to open a panel to full width, drag or arrow keys to reorder, the right and bottom edges or Shift+Arrow to resize, order and sizes kept per tab. A panel with a set height gets data-density so its contents can fit; opening it shows everything. */
function ArrangePrompts() {
  usePrompts("arrange", promptsFor("arrange"), 5);
  return null;
}

export function PanelGrid({
  tab,
  padArrange = true,
  children,
}: {
  tab: string;
  padArrange?: boolean;
  children: ReactNode;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [ord, setOrd] = useState<string[]>(() => load().ord[tab] ?? []);
  const [expanded, setExpanded] = useState<string | null>(null);
  const rects = useRef<Map<string, DOMRect> | null>(null);
  const panels = useCallback(
    () => [
      ...(root.current?.querySelectorAll<HTMLElement>(
        ":scope > [data-panel]",
      ) ?? []),
    ],
    [],
  );
  const idOf = (el: Element) => (el as HTMLElement).dataset.panel ?? "";
  const shown = useCallback(
    () =>
      panels()
        .sort((a, b) => Number(a.style.order) - Number(b.style.order))
        .map(idOf),
    [panels],
  );

  const prep = useCallback(() => {
    rects.current = new Map(
      panels().map((el) => [idOf(el), el.getBoundingClientRect()]),
    );
  }, [panels]);

  const shownOpen = useRef<string | null>(null);
  const width = useRef(0);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    width.current = el.clientWidth;
    pack(panels(), width.current);
    if (typeof ResizeObserver === "undefined") return;
    let frame = 0;
    const repack = () => {
      frame = 0;
      width.current = el.clientWidth;
      pack(panels(), width.current);
    };
    const watch = new ResizeObserver(() => {
      if (!frame) frame = requestAnimationFrame(repack);
    });
    watch.observe(el);
    const added = new MutationObserver(() =>
      pack(panels(), el.clientWidth),
    );
    added.observe(el, { childList: true });
    return () => {
      cancelAnimationFrame(frame);
      watch.disconnect();
      added.disconnect();
    };
  }, [panels]);

  const flip = useCallback(
    (before: Map<string, DOMRect>, skip?: string) => {
      const view = window.innerHeight;
      const settle = { id: "pn-flip", duration: FLIP_MS, easing: "cubic-bezier(.2,.7,.2,1)" };
      for (const el of panels()) {
        const was = before.get(idOf(el));
        if (!was || el.dataset.dragging || idOf(el) === skip) continue;
        el.getAnimations?.().forEach((a) => {
          if (a.id === "pn-flip") a.cancel();
        });
        const now = el.getBoundingClientRect();
        if ((was.bottom < 0 || was.top > view) && (now.bottom < 0 || now.top > view)) continue;
        const dx = was.left - now.left;
        const dy = was.top - now.top;
        const grewW = now.width - was.width;
        const grewH = now.height - was.height;
        const resized = Math.abs(grewW) > 1 || Math.abs(grewH) > 1;
        if (!dx && !dy && !resized) continue;
        if (resized) {
          const reveal = `inset(0 ${Math.max(0, grewW)}px ${Math.max(0, grewH)}px 0 round 16px)`;
          el.animate?.(
            [
              { transform: `translate(${dx}px, ${dy}px)`, clipPath: reveal },
              { transform: "none", clipPath: "inset(0 0 0 0 round 16px)" },
            ],
            settle,
          );
          continue;
        }
        el.animate?.([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }], settle);
      }
    },
    [panels],
  );

  useLayoutEffect(() => {
    const before = rects.current;
    rects.current = null;
    pack(panels(), width.current);
    const reduced = window.matchMedia?.(
      "(prefers-reduced-motion: reduce)",
    ).matches;
    const opened = expanded !== null && expanded !== shownOpen.current;
    const closed = expanded === null ? shownOpen.current : null;
    shownOpen.current = expanded;
    if (opened && before) {
      const target = panels().find((el) => idOf(el) === expanded);
      const box = target?.getBoundingClientRect();
      if (target && box && (box.top < 76 || box.top > window.innerHeight / 2)) {
        target.scrollIntoView?.({
          block: "start",
          behavior: reduced ? "auto" : "smooth",
        });
      }
    }
    if (closed && before) {
      const head = panels()
        .find((el) => idOf(el) === closed)
        ?.getBoundingClientRect();
      if (head && (head.top < 76 || head.top > window.innerHeight - 80))
        panels()
          .find((el) => idOf(el) === closed)
          ?.scrollIntoView?.({
            block: "nearest",
            behavior: reduced ? "auto" : "smooth",
          });
    }
    if (!before || reduced) return;
    flip(before);
  });

  const commit = useCallback(
    (next: string[], persist = true) => {
      prep();
      setOrd(next);
      if (!persist) return;
      const all = load();
      all.ord[tab] = next;
      save(all);
    },
    [prep, tab],
  );

  const reset = useCallback(() => {
    prep();
    setOrd([]);
    const all = load();
    delete all.ord[tab];
    save(all);
  }, [prep, tab]);

  const customised = ord.length > 0;
  const move = useCallback(
    (id: string, to: number, persist = true) => {
      const list = shown();
      const from = list.indexOf(id);
      const at = Math.max(0, Math.min(list.length - 1, to));
      if (from < 0 || from === at) return;
      list.splice(from, 1);
      list.splice(at, 0, id);
      commit(list, persist);
    },
    [shown, commit],
  );

  const asked = useRef<string[]>([]);
  const order = useCallback(
    (id: string): number => {
      if (!ord.length) return 1000;
      if (!asked.current.includes(id)) asked.current.push(id);
      const i = ord.indexOf(id);
      if (i >= 0) return (i + 1) * 100;
      const at = asked.current.indexOf(id);
      const known = asked.current.slice(0, at).reverse().find((x) => ord.includes(x));
      const after = asked.current.slice(known ? asked.current.indexOf(known) + 1 : 0, at).filter((x) => !ord.includes(x)).length;
      return (known ? (ord.indexOf(known) + 1) * 100 : 0) + after + 1;
    },
    [ord],
  );

  const toggle = useCallback(
    (id: string) => {
      prep();
      setExpanded((cur) => (cur === id ? null : id));
    },
    [prep],
  );

  const reorderDom = useCallback(
    (id: string, to: number) => {
      const list = shown();
      const from = list.indexOf(id);
      if (from < 0 || from === to) return;
      prep();
      const before = rects.current;
      rects.current = null;
      list.splice(from, 1);
      list.splice(to, 0, id);
      const els = panels();
      list.forEach((pid, i) => {
        const el = els.find((e) => idOf(e) === pid);
        if (el) el.style.order = String(i);
      });
      pack(els, width.current);
      if (before && !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) flip(before);
    },
    [shown, prep, panels, flip],
  );

  const dragged = useRef(false);
  const startDrag = useCallback(
    (id: string, handle: HTMLElement, pointerId: number, x: number, y: number, moving: boolean) => {
      const panel = handle.closest<HTMLElement>("[data-panel]");
      if (!panel) return;
      handle.setPointerCapture(pointerId);
      const box = panel.getBoundingClientRect();
      const gx = x - box.left;
      const gy = y - box.top;
      let px = x;
      let py = y;
      let last = 0;
      let swapped = "";
      let moved = moving;
      panel.getAnimations?.().forEach((a) => a.cancel());
      panel.dataset.dragging = "true";
      panel.style.zIndex = "6";
      panel.style.cursor = "grabbing";
      panel.style.boxShadow =
        "inset 0 0 0 1px #4a4466, 0 28px 60px -16px rgba(0,0,0,.75)";
      document.body.style.userSelect = "none";
      panel.style.willChange = "transform";
      let baseLeft = 0;
      let baseTop = 0;
      const measure = () => {
        panel.style.transform = "none";
        const r = panel.getBoundingClientRect();
        baseLeft = r.left;
        baseTop = r.top + window.scrollY;
      };
      const place = () => {
        panel.style.transform = `translate3d(${px - gx - baseLeft}px, ${py + window.scrollY - gy - baseTop}px, 0) scale(1.015)`;
      };
      measure();
      place();
      let frame = 0;
      const step = () => {
        frame = 0;
        place();
        if (py < 72) window.scrollBy(0, -14);
        else if (py > window.innerHeight - 48) window.scrollBy(0, 14);
        const hit =
          document
            .elementsFromPoint(px, py)
            .map((el) => el.closest<HTMLElement>("[data-panel]"))
            .find((el) => el && el !== panel) ?? null;
        const now = performance.now();
        if (!hit || !root.current?.contains(hit) || hit.dataset.panel === id) {
          swapped = "";
          return;
        }
        if (hit.dataset.panel === swapped || now - last < 150) return;
        const list = shown();
        const target = list.indexOf(hit.dataset.panel ?? "");
        if (target < 0) return;
        const onto = hit.getBoundingClientRect();
        const sameRow = Math.abs(onto.top - (baseTop - window.scrollY)) < 8;
        const forward = target > list.indexOf(id);
        const past = sameRow
          ? forward ? px >= onto.left + onto.width / 2 : px <= onto.left + onto.width / 2
          : forward ? py >= onto.top + onto.height / 2 : py <= onto.top + onto.height / 2;
        if (!past) return;
        last = now;
        swapped = hit.dataset.panel ?? "";
        reorderDom(id, target);
        measure();
        place();
      };
      const over = (ev: globalThis.PointerEvent) => {
        px = ev.clientX;
        py = ev.clientY;
        moved = true;
        if (!frame) frame = requestAnimationFrame(step);
      };
      const rescroll = () => {
        if (!frame) frame = requestAnimationFrame(step);
      };
      window.addEventListener("scroll", rescroll, { passive: true });
      const done = () => {
        handle.removeEventListener("pointermove", over);
        handle.removeEventListener("pointerup", done);
        handle.removeEventListener("pointercancel", done);
        cancelAnimationFrame(frame);
        window.removeEventListener("scroll", rescroll);
        panel.style.willChange = "";
        if (moved) {
          const final = shown();
          const all = load();
          all.ord[tab] = final;
          save(all);
          setOrd(final);
        }
        const from = panel.style.transform;
        delete panel.dataset.dragging;
        panel.style.transform = "";
        panel.style.cursor = "";
        panel.style.boxShadow = "";
        document.body.style.userSelect = "";
        if (
          moved &&
          from &&
          from !== "none" &&
          !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
        )
          panel
            .animate?.([{ transform: from }, { transform: "none" }], {
              duration: FLIP_MS,
              easing: "cubic-bezier(.2,.7,.2,1)",
            })
            .addEventListener("finish", () => {
              if (!panel.dataset.dragging) panel.style.zIndex = "";
            });
        else panel.style.zIndex = "";
        dragged.current = moved;
        setTimeout(() => (dragged.current = false), 0);
      };
      handle.addEventListener("pointermove", over);
      handle.addEventListener("pointerup", done);
      handle.addEventListener("pointercancel", done);
    },
    [shown, reorderDom, tab],
  );
  const grab = useCallback(
    (id: string, e: PointerEvent<HTMLElement>) => {
      if (e.button !== 0) return;
      e.preventDefault();
      startDrag(id, e.currentTarget, e.pointerId, e.clientX, e.clientY, false);
    },
    [startDrag],
  );
  /** A press on a panel's head: past a few pixels it drags the panel, otherwise it stays a click. */
  const pressHead = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const touch = e.pointerType === "touch";
    const t = e.target as HTMLElement;
    const panel = t.closest<HTMLElement>("[data-panel]");
    const head = touch ? panel : t.closest<HTMLElement>(".pn-head");
    if (!head || !panel || panel.parentElement !== root.current || panel.dataset.open === "true" || panel.dataset.fixed === "true") return;
    const hit = t.closest("button,a,input,select,textarea,label,[role=slider],[data-chart]");
    if (hit && !hit.closest(".pn-title")) return;
    const fromX = e.clientX;
    const fromY = e.clientY;
    const id = e.pointerId;
    let lastX = fromX;
    let lastY = fromY;
    let timer = 0;
    const block = (ev: Event) => ev.preventDefault();
    const release = () => {
      window.removeEventListener("touchmove", block);
      window.removeEventListener("contextmenu", block);
      window.removeEventListener("pointerup", release);
      window.removeEventListener("pointercancel", release);
    };
    const watch = (ev: globalThis.PointerEvent) => {
      if (ev.pointerId !== id) return;
      lastX = ev.clientX;
      lastY = ev.clientY;
      const far = Math.hypot(lastX - fromX, lastY - fromY);
      if (touch) {
        if (far > TOUCH_SLOP) stop();
        return;
      }
      if (far < DRAG_FROM) return;
      stop();
      window.getSelection()?.removeAllRanges();
      startDrag(panel.dataset.panel ?? "", head, id, ev.clientX, ev.clientY, true);
    };
    const stop = () => {
      window.clearTimeout(timer);
      window.removeEventListener("pointermove", watch);
      window.removeEventListener("pointerup", stop);
      window.removeEventListener("pointercancel", stop);
    };
    if (touch) {
      window.addEventListener("contextmenu", block);
      window.addEventListener("pointerup", release);
      window.addEventListener("pointercancel", release);
      timer = window.setTimeout(() => {
        stop();
        window.addEventListener("touchmove", block, { passive: false });
        navigator.vibrate?.(12);
        startDrag(panel.dataset.panel ?? "", head, id, lastX, lastY, true);
      }, HOLD_MS);
    }
    window.addEventListener("pointermove", watch);
    window.addEventListener("pointerup", stop);
    window.addEventListener("pointercancel", stop);
  };

  const click = useCallback(
    (e: MouseEvent<HTMLDivElement>) => {
      const t = e.target as HTMLElement;
      const panel = t.closest<HTMLElement>("[data-panel]");
      if (
        !panel ||
        dragged.current ||
        panel.dataset.fixed === "true"
      )
        return;
      const hit = t.closest(
        "button,a,input,select,textarea,label,[role=button],[role=tab],[role=link],[data-chart]",
      );
      if (hit && panel.contains(hit) && hit !== panel) return;
      if (window.getSelection()?.toString()) return;
      toggle(panel.dataset.panel ?? "");
    },
    [toggle],
  );

  const nudge = useCallback(
    (id: string, e: KeyboardEvent<HTMLElement>) => {
      const step =
        e.key === "ArrowUp" || e.key === "ArrowLeft"
          ? -1
          : e.key === "ArrowDown" || e.key === "ArrowRight"
            ? 1
            : 0;
      if (!step) return;
      e.preventDefault();
      if (e.shiftKey) return;
      const handle = e.currentTarget;
      move(id, shown().indexOf(id) + step);
      requestAnimationFrame(() => handle.focus());
      window.setTimeout(
        () => handle.scrollIntoView?.({ block: "nearest" }),
        FLIP_MS + 20,
      );
    },
    [shown, move],
  );

  const snapshot = useCallback(() => {
    const was = { ord };
    return () => {
      prep();
      setOrd(was.ord);
      const all = load();
      all.ord[tab] = was.ord;
      save(all);
    };
  }, [ord, prep, tab]);
  const { arranging, finish } = usePanelArrange({
    root,
    enabled: padArrange,
    shown,
    move,
    snapshot,
    reset,
  });

  const ctx = useMemo(() => ({ order, expanded, toggle, grab, nudge }), [order, expanded, toggle, grab, nudge]);

  return (
    <GridContext.Provider value={ctx}>
      <div
        ref={root}
        className="pg"
        data-expanded={expanded ? "true" : undefined}
        data-arranging={arranging ? "true" : undefined}
        onClickCapture={(e) => {
          if (dragged.current) {
            e.preventDefault();
            e.stopPropagation();
            return;
          }
          if (!arranging) return;
          e.preventDefault();
          e.stopPropagation();
          finish();
        }}
        onClick={click}
        onPointerDown={(e) => {
          pressHead(e);
        }}
      >
        {arranging && <ArrangePrompts />}
        {children}
        {customised && (
          <div className="pg-reset">
            <button type="button" onClick={reset}>
              <i className="ph ph-arrow-counter-clockwise" aria-hidden="true" />{" "}
              {t("Reset layout")}
            </button>
          </div>
        )}
      </div>
    </GridContext.Provider>
  );
}
