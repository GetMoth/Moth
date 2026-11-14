import { useCallback, type FocusEvent } from "react";
import { useDisplay } from "../../shell/display";

/** The figure a focused bar reports: its value and what it is a value of. */
export type Focused = { value: string; label: string };

/** What the focused bar of a chart tells the key figure: read from the stop's own attributes when focus lands in the chart. */
export function focusedOf(e: FocusEvent<HTMLElement>): Focused | null {
  const el = e.target instanceof HTMLElement ? e.target.closest<HTMLElement>("[data-chart]") : null;
  return el ? { value: el.dataset.chartValue ?? "", label: el.dataset.chartLabel ?? "" } : null;
}

/** Focus moved out of the chart's section. */
export const leftChart = (e: FocusEvent<HTMLElement>) => !e.currentTarget.contains(e.relatedTarget as Node | null);

/** "Wed 21 Jan · 3.2h" is the label and the value of a bar; a tip with no separator is all label. */
export function fromTip(tip: string): Focused {
  const at = tip.indexOf(" · ");
  return at < 0 ? { label: tip, value: "" } : { label: tip.slice(0, at), value: tip.slice(at + 3) };
}

/** A chart that scrolls sideways is a named, focusable region on desktop and phone, so the keyboard can scroll it; on a TV its bars are the stops. */
export function useScrollRegion(label: string): { tabIndex?: 0; role?: "region"; "aria-label"?: string } {
  const { tv } = useDisplay();
  return tv ? {} : { tabIndex: 0, role: "region", "aria-label": label };
}

type Place = { /** Which way the D-pad steps along this chart's bars (default across). */ axis?: "x" | "y"; col?: number; row?: number };

export type StopAttrs = Record<string, string | number | undefined>;

/** The attributes that make one bar of a chart a D-pad stop in TV mode (nothing on the desktop, which keeps its tooltips). */
export function useChartStop() {
  const { tv } = useDisplay();
  return useCallback(
    (chart: string, index: number, focused: Focused, place: Place = {}): StopAttrs =>
      tv
        ? {
            tabIndex: 0,
            role: "group",
            "aria-label": focused.value ? `${focused.label}, ${focused.value}` : focused.label,
            "data-focus-key": `yr:${chart}:${index}`,
            "data-chart": chart,
            "data-chart-axis": place.axis,
            "data-col": place.col,
            "data-row": place.row,
            "data-chart-value": focused.value,
            "data-chart-label": focused.label,
          }
        : {},
    [tv],
  );
}

type Peer = { el: HTMLElement; col: number; row: number };

const num = (v: string | undefined) => (v === undefined ? NaN : Number(v));

function peersOf(el: HTMLElement): HTMLElement[] {
  const scope = el.closest("section.yr-chart") ?? el.ownerDocument;
  return Array.from(scope.querySelectorAll<HTMLElement>(`[data-chart="${el.dataset.chart}"]`));
}

function gridStep(el: HTMLElement, dir: "left" | "right" | "up" | "down"): boolean {
  const cells: Peer[] = peersOf(el).map((p) => ({ el: p, col: num(p.dataset.col), row: num(p.dataset.row) }));
  const here = cells.find((c) => c.el === el);
  if (!here) return false;
  const lateral = dir === "left" || dir === "right";
  const sign = dir === "left" || dir === "up" ? -1 : 1;
  const nearest = (list: Peer[], from: number, key: "row" | "col") => list.sort((a, b) => Math.abs(a[key] - from) - Math.abs(b[key] - from))[0];
  if (lateral) {
    const col = here.col + sign;
    const target = nearest(cells.filter((c) => c.col === col), here.row, "row");
    target?.el.focus();
    return true;
  }
  const along = cells.filter((c) => c.col === here.col && (c.row - here.row) * sign > 0).sort((a, b) => (a.row - b.row) * sign);
  if (!along[0]) return false;
  along[0].el.focus();
  return true;
}

/**
 * The D-pad inside a chart: left and right step through the bars (up and down for a vertical list), a heat map steps a day up
 * and down and a week left and right. At the end of a chart a press stays put along the chart's axis and leaves it across it.
 * Returns false when focus is not on a chart bar, so the normal movement answers.
 */
export function stepChart(active: Element | null, dir: "left" | "right" | "up" | "down"): boolean {
  const el = active instanceof HTMLElement ? active.closest<HTMLElement>("[data-chart]") : null;
  if (!el || (active !== el && active?.closest("button, a, input"))) return false;
  if (el.dataset.col !== undefined) return gridStep(el, dir);
  const vertical = el.dataset.chartAxis === "y";
  const along = vertical ? dir === "up" || dir === "down" : dir === "left" || dir === "right";
  if (!along) return false;
  const peers = peersOf(el);
  const next = peers[peers.indexOf(el) + (dir === "left" || dir === "up" ? -1 : 1)];
  next?.focus();
  return true;
}
