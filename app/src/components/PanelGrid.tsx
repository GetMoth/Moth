import {
  useCallback,
  useEffect,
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
import { usePhone } from "../shell/usePhonePlatform";
import { useDisplay } from "../shell/display";
import { usePanelArrange } from "./usePanelArrange";
import { t } from "../i18n/t";

const KEY = "moth-v24-panels";
const FLIP_MS = 280;
const OPEN_COLS = 8;
const DRAG_FROM = 6;
const EDGE_IN = 14;
const EDGE_OUT = 8;
const EDGE_TOUCH = 26;
const HOLD_MS = 380;
const TOUCH_SLOP = 10;
const BIG_H = 420;
const BIG_COLS = 8;
const MIN_COLS = 3;
const MIN_PX = 280;
const GAP = 16;
const RESIZE_FROM = 560;
const MIN_H = 120;
const MAX_H = 1400;
const H_STEP = 8;
const GLANCE_BELOW = 260;
const COMPACT_BELOW = 420;

type Saved = {
  ord: Record<string, string[]>;
  cols: Record<string, Record<string, number>>;
  rows: Record<string, Record<string, number>>;
};

function numbers(raw: unknown, min: number, max: number) {
  return raw && typeof raw === "object"
    ? Object.fromEntries(
        Object.entries(raw as Record<string, unknown>).map(([tab, m]) => [
          tab,
          Object.fromEntries(
            Object.entries(
              (m && typeof m === "object" ? m : {}) as Record<string, unknown>,
            ).filter(([, n]) => typeof n === "number" && n >= min && n <= max),
          ) as Record<string, number>,
        ]),
      )
    : {};
}

function load(): Saved {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "null") as {
      ord?: unknown;
    } | null;
    const ord = raw?.ord && typeof raw.ord === "object" ? raw.ord : {};
    const more = raw as { cols?: unknown; rows?: unknown } | null;
    return {
      cols: numbers(more?.cols, MIN_COLS, 12),
      rows: numbers(more?.rows, MIN_H, MAX_H),
      ord: Object.fromEntries(
        Object.entries(ord).filter(
          ([, v]) => Array.isArray(v) && v.every((x) => typeof x === "string"),
        ) as [string, string[]][],
      ),
    };
  } catch {
    return { ord: {}, cols: {}, rows: {} };
  }
}

const BASE: Record<"xl" | "wide" | "mid" | "narrow", [number, number, number]> =
  { xl: [3, 4, 6], wide: [4, 6, 12], mid: [6, 12, 12], narrow: [12, 12, 12] };

/** Picks each panel's span from its size tier, then packs rows. A resized panel keeps the width it was given and the next panel moves up beside it when it fits. Every row always fills all twelve columns: what it has left goes to its panels that were not resized, or else to its last panel. */
function pack(
  els: HTMLElement[],
  width: number,
  pinned: Record<string, number> = {},
  heights: Record<string, number> = {},
) {
  const tier =
    width && width < RESIZE_FROM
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
  const own = (el: HTMLElement) => {
    if (el.dataset.open === "true") return tier === "wide" || tier === "xl" ? (el.dataset.size === "l" ? undefined : OPEN_COLS) : undefined;
    const cols = pinned[el.dataset.panel ?? ""];
    return !cols || tier === "narrow" ? undefined : Math.min(12, Math.max(floor, cols));
  };
  const base = (el: HTMLElement) =>
    own(el) ?? (el.dataset.open === "true" || tier === "narrow" ? 12 : el.dataset.size === "s" ? s : el.dataset.size === "m" ? m : l);
  const ordered = [...els].sort(
    (a, b) => Number(a.style.order) - Number(b.style.order),
  );
  let row: { el: HTMLElement; span: number }[] = [];
  let used = 0;
  const flush = () => {
    const takers = row.filter((r) => !own(r.el));
    const extra = takers.length ? Math.floor((12 - used) / takers.length) : 0;
    const last = takers[takers.length - 1];
    const tall =
      Math.max(
        0,
        ...row
          .filter((r) => r.el.dataset.open !== "true")
          .map((r) => heights[r.el.dataset.panel ?? ""] ?? 0),
      );
    row.forEach((r) => {
      if (tall && r.el.dataset.open !== "true") {
        r.el.style.setProperty("--pn-h", `${tall}px`);
        r.el.dataset.density = tall < GLANCE_BELOW ? "glance" : tall < COMPACT_BELOW ? "compact" : "roomy";
      } else {
        r.el.style.removeProperty("--pn-h");
        delete r.el.dataset.density;
      }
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
      const beside =
        !own(el) &&
        room >= floor &&
        row.length > 0 &&
        row.every((r) => own(r.el));
      if (beside) span = room;
      else flush();
    }
    row.push({ el, span });
    used += span;
  }
  flush();
  for (const el of els) {
    if (el.dataset.density && el.scrollHeight > el.clientHeight + 1) el.dataset.clipped = "true";
    else delete el.dataset.clipped;
  }
}

/** The panels sharing a row with this one, read from the spans the last pack gave them. */
function rowMates(els: HTMLElement[], id: string) {
  const ordered = [...els].sort((a, b) => Number(a.style.order) - Number(b.style.order));
  let row: string[] = [];
  let used = 0;
  for (const el of ordered) {
    const span = Number(el.style.getPropertyValue("--fill")) || 12;
    if (used + span > 12) {
      if (row.includes(id)) break;
      row = [];
      used = 0;
    }
    row.push(el.dataset.panel ?? "");
    used += span;
  }
  return row.includes(id) ? row.filter((p) => p !== id) : [];
}

function save(all: Saved) {
  try {
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    /* private window or blocked storage: the order simply isn't remembered */
  }
}

function ArrangePrompts() {
  usePrompts("arrange", promptsFor("arrange"), 5);
  return null;
}

/** One tab's twelve-column panel grid: widths follow each panel's size and the row it lands in, click a panel title to open a panel to full width, drag or arrow keys to reorder, order kept per tab. On the desktop layout only, the right and bottom edges or Shift+Arrow resize a panel, sizes are kept per tab, and a panel with a set height gets data-density so its contents can fit; opening it shows everything. Phone, TV and Steam Deck ignore saved sizes. */
export function PanelGrid({
  tab,
  padArrange = true,
  children,
}: {
  tab: string;
  padArrange?: boolean;
  children: ReactNode;
}) {
  const phone = usePhone();
  const { tv, deck } = useDisplay();
  const desktop = !phone && !tv && !deck;
  const sizable = useRef(desktop);
  const root = useRef<HTMLDivElement>(null);
  const [ord, setOrd] = useState<string[]>(() => load().ord[tab] ?? []);
  const [expanded, setExpanded] = useState<string | null>(null);
  const rects = useRef<Map<string, DOMRect> | null>(null);
  const pinned = useRef<Record<string, number>>(desktop ? (load().cols[tab] ?? {}) : {});
  const heights = useRef<Record<string, number>>(desktop ? (load().rows[tab] ?? {}) : {});
  const [pinCount, setPinCount] = useState(() => {
    if (!desktop) return 0;
    const all = load();
    return Object.keys(all.cols[tab] ?? {}).length + Object.keys(all.rows[tab] ?? {}).length;
  });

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
    if (sizable.current === desktop) return;
    sizable.current = desktop;
    const all = load();
    pinned.current = desktop ? (all.cols[tab] ?? {}) : {};
    heights.current = desktop ? (all.rows[tab] ?? {}) : {};
    setPinCount(Object.keys(pinned.current).length + Object.keys(heights.current).length);
    pack(panels(), width.current, pinned.current, heights.current);
  }, [desktop, tab, panels]);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    width.current = el.clientWidth;
    pack(panels(), width.current, pinned.current, heights.current);
    if (typeof ResizeObserver === "undefined") return;
    let frame = 0;
    const repack = () => {
      frame = 0;
      width.current = el.clientWidth;
      pack(panels(), width.current, pinned.current, heights.current);
    };
    const watch = new ResizeObserver(() => {
      if (!frame) frame = requestAnimationFrame(repack);
    });
    watch.observe(el);
    const added = new MutationObserver(() =>
      pack(panels(), el.clientWidth, pinned.current, heights.current),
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
    pack(panels(), width.current, pinned.current, heights.current);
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
    pinned.current = {};
    heights.current = {};
    setPinCount(0);
    const all = load();
    delete all.ord[tab];
    delete all.cols[tab];
    delete all.rows[tab];
    save(all);
  }, [prep, tab]);

  const customised = ord.length > 0 || pinCount > 0;
  const [sizeRev, setSizeRev] = useState(0);
  const big = useCallback(
    (id: string) => (heights.current[id] ?? 0) >= BIG_H || (pinned.current[id] ?? 0) >= BIG_COLS,
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [sizeRev, pinCount],
  );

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

  const [said, setSaid] = useState("");
  const moveAloud = useCallback(
    (id: string, to: number, persist?: boolean) => {
      const count = shown().length;
      const from = shown().indexOf(id);
      const at = Math.max(0, Math.min(count - 1, to));
      move(id, to, persist);
      if (from < 0 || from === at) return;
      const name = panels().find((p) => idOf(p) === id)?.querySelector(".pn-title")?.textContent?.trim();
      setSaid(t("Moved {} to position {}", name || id, at + 1));
    },
    [shown, move, panels],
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
      pack(els, width.current, pinned.current, heights.current);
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

  const pin = useCallback(
    (id: string, cols: number | null, persist: boolean) => {
      if (!sizable.current) return;
      const next = { ...pinned.current };
      if (cols === null) delete next[id];
      else {
        next[id] = Math.max(MIN_COLS, Math.min(12, cols));
        for (const mate of rowMates(panels(), id)) delete next[mate];
      }
      pinned.current = next;
      setPinCount(Object.keys(next).length + Object.keys(heights.current).length);
      pack(panels(), width.current, next, heights.current);
      if (!persist) return;
      setSizeRev((n) => n + 1);
      const all = load();
      all.cols[tab] = next;
      save(all);
    },
    [panels, tab],
  );

  const pinHeight = useCallback(
    (id: string, px: number | null, persist: boolean) => {
      if (!sizable.current) return;
      const next = { ...heights.current };
      if (px === null) delete next[id];
      else {
        next[id] = Math.max(MIN_H, Math.min(MAX_H, Math.round(px / H_STEP) * H_STEP));
        for (const mate of rowMates(panels(), id)) delete next[mate];
      }
      heights.current = next;
      setPinCount(Object.keys(pinned.current).length + Object.keys(next).length);
      pack(panels(), width.current, pinned.current, next);
      if (!persist) return;
      setSizeRev((n) => n + 1);
      const all = load();
      all.rows[tab] = next;
      save(all);
    },
    [panels, tab],
  );

  const sized = useRef(false);
  const edge = (e: { clientX: number; clientY: number; target: EventTarget | null }, touch = false) => {
    if (!sizable.current) return null;
    const narrow = width.current < RESIZE_FROM;
    if (narrow && !touch) return null;
    const t = e.target as HTMLElement;
    if (!root.current?.contains(t)) return null;
    const rtl = getComputedStyle(root.current).direction === "rtl";
    for (const panel of panels()) {
      const box = panel.getBoundingClientRect();
      const start = rtl ? e.clientX > box.right : e.clientX < box.left;
      const out = rtl ? e.clientX < box.left - EDGE_OUT : e.clientX > box.right + EDGE_OUT;
      if (panel.dataset.open === "true" || start || e.clientY < box.top) continue;
      if (out || e.clientY > box.bottom + EDGE_OUT) continue;
      if (
        panel.contains(t) &&
        t !== panel &&
        t.closest("button,a,input,select,textarea,label,[role=button],[role=tab],[role=slider],[role=link]")
      )
        return null;
      const x = !narrow && (rtl ? e.clientX < box.left + EDGE_IN : e.clientX > box.right - EDGE_IN);
      const y = e.clientY > box.bottom - (touch ? EDGE_TOUCH : EDGE_IN);
      return x || y ? { panel, x, y } : null;
    }
    return null;
  };
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const hold = (ev: TouchEvent) => {
      const t = ev.touches[0];
      if (t && ev.touches.length === 1 && edge(t, true)) ev.preventDefault();
    };
    el.addEventListener("touchstart", hold, { passive: false });
    return () => el.removeEventListener("touchstart", hold);
  });
  const hot = useRef<HTMLElement | null>(null);
  const hover = (e: PointerEvent<HTMLDivElement>) => {
    if (e.buttons) return;
    const on = edge(e);
    const last = hot.current;
    if (last && last !== on?.panel) {
      delete last.dataset.edge;
      delete last.dataset.edgeY;
    }
    hot.current = on?.panel ?? null;
    (e.currentTarget as HTMLElement).style.cursor = !on ? "" : on.x && on.y ? "nwse-resize" : on.x ? "col-resize" : "row-resize";
    if (!on) return;
    if (on.x) on.panel.dataset.edge = "true";
    else delete on.panel.dataset.edge;
    if (on.y) on.panel.dataset.edgeY = "true";
    else delete on.panel.dataset.edgeY;
  };
  const resize = (e: PointerEvent<HTMLDivElement>) => {
    const on = edge(e, e.pointerType === "touch");
    if (!on || e.button !== 0) return;
    const { panel, x, y } = on;
    const id = panel.dataset.panel ?? "";
    const grid = root.current as HTMLDivElement;
    const gridStyle = getComputedStyle(grid);
    const rtl = gridStyle.direction === "rtl";
    const gap = parseFloat(gridStyle.columnGap) || GAP;
    const col = (grid.clientWidth - 11 * gap) / 12;
    const box = panel.getBoundingClientRect();
    const zoom = box.width / (panel.offsetWidth || box.width) || 1;
    e.preventDefault();
    grid.setPointerCapture(e.pointerId);
    document.body.style.userSelect = "none";
    document.body.style.cursor = x && y ? "nwse-resize" : x ? "col-resize" : "row-resize";
    panel.dataset.resizing = "true";
    panel.getAnimations?.().forEach((a) => {
      if (a.id === "pn-flip") a.cancel();
    });
    const startW = box.width / zoom;
    const startH = box.height / zoom;
    const gridBox = grid.getBoundingClientRect();
    const roomW = (rtl ? box.right - gridBox.left : gridBox.right - box.left) / zoom;
    const floor = Math.max(MIN_COLS, Math.ceil((MIN_PX + gap) / (col + gap)));
    const startY = window.scrollY;
    const snap = document.createElement("div");
    snap.className = "pn-snap";
    if (rtl) snap.style.right = `${(gridBox.right - box.right) / zoom}px`;
    else snap.style.left = `${(box.left - gridBox.left) / zoom}px`;
    snap.style.top = `${(box.top - gridBox.top) / zoom}px`;
    snap.style.width = `${startW}px`;
    snap.style.height = `${startH}px`;
    grid.appendChild(snap);
    panel.style.overflow = "hidden";
    let cols = pinned.current[id] ?? 0;
    let tall = heights.current[id] ?? 0;
    let moved = false;
    let px = e.clientX;
    let py = e.clientY;
    let frame = 0;
    const paint = () => {
      frame = 0;
      if (x) {
        const w = Math.max(floor * col + (floor - 1) * gap, Math.min(roomW, (rtl ? box.right - px : px - box.left) / zoom));
        cols = Math.max(floor, Math.min(12, Math.round((w + gap) / (col + gap))));
        panel.style.width = `${w}px`;
        snap.style.width = `${cols * col + (cols - 1) * gap}px`;
      }
      if (y) {
        const h = Math.max(MIN_H, Math.min(MAX_H, (py - box.top + (window.scrollY - startY) * zoom) / zoom));
        tall = Math.round(h / H_STEP) * H_STEP;
        panel.style.height = `${h}px`;
        panel.style.marginBottom = `${startH - h}px`;
        panel.dataset.density = h < GLANCE_BELOW ? "glance" : h < COMPACT_BELOW ? "compact" : "roomy";
        snap.style.height = `${tall}px`;
      }
    };
    const over = (ev: globalThis.PointerEvent) => {
      px = ev.clientX;
      py = ev.clientY;
      moved = true;
      if (!frame) frame = requestAnimationFrame(paint);
    };
    const done = () => {
      grid.removeEventListener("pointermove", over);
      grid.removeEventListener("pointerup", done);
      grid.removeEventListener("pointercancel", done);
      cancelAnimationFrame(frame);
      if (moved) paint();
      document.body.style.userSelect = "";
      document.body.style.cursor = "";
      delete panel.dataset.resizing;
      snap.remove();
      const was = panel.getBoundingClientRect();
      const before = new Map(panels().map((el) => [idOf(el), el.getBoundingClientRect()]));
      panel.style.width = "";
      panel.style.height = "";
      panel.style.marginBottom = "";
      panel.style.overflow = "";
      if (moved && x && cols) pin(id, cols, true);
      if (moved && y && tall) pinHeight(id, tall, true);
      if (moved && !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) {
        flip(before, id);
        const now = panel.getBoundingClientRect();
        panel.animate?.(
          [
            { width: `${was.width / zoom}px`, height: `${was.height / zoom}px` },
            { width: `${now.width / zoom}px`, height: `${now.height / zoom}px` },
          ],
          { id: "pn-flip", duration: FLIP_MS, easing: "cubic-bezier(.2,.7,.2,1)" },
        );
      }
      sized.current = moved;
      setTimeout(() => (sized.current = false), 0);
    };
    grid.addEventListener("pointermove", over);
    grid.addEventListener("pointerup", done);
    grid.addEventListener("pointercancel", done);
  };

  const click = useCallback(
    (e: MouseEvent<HTMLDivElement>) => {
      const t = e.target as HTMLElement;
      const panel = t.closest<HTMLElement>("[data-panel]");
      if (
        !panel ||
        dragged.current ||
        sized.current ||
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
      if (e.shiftKey && !sizable.current) return;
      if (e.shiftKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
        const el = panels().find((p) => idOf(p) === id);
        const now = pinned.current[id] ?? (Number(el?.style.getPropertyValue("--fill")) || 12);
        const rtl = !!el && getComputedStyle(el).direction === "rtl";
        pin(id, now + (rtl ? -step : step), true);
        return;
      }
      if (e.shiftKey) {
        const el = panels().find((p) => idOf(p) === id);
        pinHeight(id, (el?.offsetHeight ?? MIN_H) + step * 40, true);
        return;
      }
      const handle = e.currentTarget;
      const across = e.key === "ArrowLeft" || e.key === "ArrowRight";
      const mirrored = across && getComputedStyle(handle).direction === "rtl";
      moveAloud(id, shown().indexOf(id) + (mirrored ? -step : step));
      requestAnimationFrame(() => handle.focus());
      window.setTimeout(
        () => handle.scrollIntoView?.({ block: "nearest" }),
        FLIP_MS + 20,
      );
    },
    [shown, moveAloud, pin, pinHeight, panels],
  );

  const snapshot = useCallback(() => {
    const was = { ord, cols: pinned.current, rows: heights.current };
    return () => {
      prep();
      setOrd(was.ord);
      pinned.current = was.cols;
      heights.current = was.rows;
      setPinCount(Object.keys(was.cols).length + Object.keys(was.rows).length);
      const all = load();
      all.ord[tab] = was.ord;
      all.cols[tab] = was.cols;
      all.rows[tab] = was.rows;
      save(all);
    };
  }, [ord, prep, tab]);
  const { arranging, finish } = usePanelArrange({
    root,
    enabled: padArrange,
    shown,
    move: moveAloud,
    snapshot,
    reset,
  });

  const ctx = useMemo(() => ({ order, expanded, toggle, grab, nudge, big, sizable: desktop }), [order, expanded, toggle, grab, nudge, big, desktop]);

  return (
    <GridContext.Provider value={ctx}>
      <div
        ref={root}
        className="pg"
        data-sizable={desktop ? "true" : undefined}
        data-expanded={expanded ? "true" : undefined}
        data-arranging={arranging ? "true" : undefined}
        onClickCapture={(e) => {
          if (dragged.current || sized.current) {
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
          resize(e);
          if (!e.defaultPrevented) pressHead(e);
        }}
        onPointerMove={hover}
        onPointerLeave={(e) => {
          if (e.buttons) return;
          e.currentTarget.style.cursor = "";
          const last = hot.current;
          if (last) {
            delete last.dataset.edge;
            delete last.dataset.edgeY;
          }
          hot.current = null;
        }}
      >
        {arranging && <ArrangePrompts />}
        {children}
        <div className="m-sr-only" aria-live="polite">{said}</div>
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
