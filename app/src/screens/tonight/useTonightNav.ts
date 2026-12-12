import { useRef } from "react";
import { nearestX, nextStage, stepInRow, type Stage } from "../../pad/rowNav";
import { usePadAction } from "../../pad/usePadAction";
import { TIME_CHIPS_SELECTOR } from "../../pad/focusedStop";
import { FOCUSABLE, focusables, pickElement } from "../../shell/spatialNav";

const TAB_BAR = ".tvbar-tabs";

type Anchor = { el: HTMLElement; x: number };

const usable = (el: HTMLElement) => !el.hasAttribute("disabled") && !el.closest("[data-pad-skip]");
const centre = (el: HTMLElement) => {
  const r = el.getBoundingClientRect();
  return r.left + r.width / 2;
};

const middle = (el: HTMLElement) => {
  const r = el.getBoundingClientRect();
  return r.top + r.height / 2;
};

function across(all: Record<Stage, HTMLElement[]>, from: Stage, active: HTMLElement, d: 1 | -1): boolean {
  const y = middle(active);
  const nearestY = (row: HTMLElement[]) => row.reduce<HTMLElement | undefined>((best, el) => (!best || Math.abs(middle(el) - y) < Math.abs(middle(best) - y) ? el : best), undefined);
  if (from === "hero") {
    const x = centre(active);
    const line = all.hero.filter((el) => el !== active && Math.abs(middle(el) - y) < active.getBoundingClientRect().height / 2 && (centre(el) - x) * d > 0);
    const near = line.sort((p, q) => Math.abs(centre(p) - x) - Math.abs(centre(q) - x))[0];
    if (near) {
      near.focus();
      return true;
    }
    if (d === 1 && all.pick.length) {
      nearestY(all.pick)?.focus();
      return true;
    }
    return true;
  }
  if (d === -1 && all.hero.length) {
    const target = all.hero.reduce((best, el) => {
      const gap = Math.abs(middle(el) - y) - Math.abs(middle(best) - y);
      return gap < -1 || (Math.abs(gap) <= 1 && centre(el) > centre(best)) ? el : best;
    });
    target.focus();
    return true;
  }
  return false;
}

function rowOf(doc: Document, slot: string): HTMLElement[] {
  return Array.from(doc.querySelectorAll<HTMLElement>(`[data-focus-key^="${slot}:"]`)).filter(usable);
}

function chipsOf(doc: Document): HTMLElement[] {
  return Array.from(doc.querySelectorAll<HTMLElement>(`${TIME_CHIPS_SELECTOR} input[type="radio"]`)).filter((el) => !el.hasAttribute("disabled"));
}

function headOf(doc: Document): HTMLElement[] {
  const section = doc.querySelector<HTMLElement>('section[data-section="up-next"]');
  if (!section) return [];
  return Array.from(section.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => usable(el) && !el.hasAttribute("data-focus-key") && !el.closest('[role="list"]'));
}

function stages(doc: Document): Record<Stage, HTMLElement[]> {
  return { chips: chipsOf(doc), hero: rowOf(doc, "hero"), pick: rowOf(doc, "pick"), head: headOf(doc), up: rowOf(doc, "up") };
}

function stageOf(all: Record<Stage, HTMLElement[]>, active: Element | null): Stage | null {
  return (Object.keys(all) as Stage[]).find((s) => all[s].some((el) => el === active)) ?? null;
}

function lineBeyond(row: HTMLElement[], active: HTMLElement, d: 1 | -1, x: number): HTMLElement | undefined {
  const y = middle(active);
  const half = active.getBoundingClientRect().height / 2;
  const beyond = row.filter((el) => el !== active && (middle(el) - y) * d > half);
  if (!beyond.length) return undefined;
  const gap = Math.min(...beyond.map((el) => Math.abs(middle(el) - y)));
  const line = beyond.filter((el) => Math.abs(middle(el) - y) - gap <= half);
  return line[nearestX(line.map(centre), x)];
}

function stayOnPage(active: Element | null, d: 1 | -1): boolean {
  const page = active instanceof HTMLElement ? active.closest<HTMLElement>(".tn") : null;
  if (!page || !(active instanceof HTMLElement)) return false;
  pickElement(focusables(page), active, [d, 0])?.focus();
  return true;
}

/**
 * Tonight's D-pad (rationale in app/README.md, "Controller prompts and Tonight's D-pad"): time chips, hero buttons, picks and Up next
 * covers are rows. Left and right stay inside the row; up and down go to the neighbouring row's stop nearest the column
 * the press started from, and coming back returns to that column. Press off the ends falls through to the default.
 */
export function useTonightNav(enabled: boolean) {
  const anchor = useRef<Anchor | null>(null);

  const vertical = (d: 1 | -1): boolean => {
    const doc = document;
    const all = stages(doc);
    const active = doc.activeElement;
    const from = stageOf(all, active);
    if (!(active instanceof HTMLElement)) return false;
    if (!from) {
      if (d !== 1 || !active.closest(TAB_BAR)) return false;
      const top = all.chips.find((el) => (el as HTMLInputElement).checked) ?? all.chips[0] ?? all.hero[0];
      if (!top) return false;
      top.focus();
      return true;
    }
    const x = anchor.current?.el === active ? anchor.current.x : centre(active);
    const within = from === "hero" || from === "pick" ? lineBeyond(all[from], active, d, x) : undefined;
    if (within) {
      anchor.current = { el: within, x };
      within.focus();
      return true;
    }
    const to = nextStage(from, d, (s) => all[s].length > 0);
    if (!to) {
      const tab = d === -1 ? doc.querySelector<HTMLElement>(`${TAB_BAR} [aria-current="page"]`) : null;
      if (!tab) return false;
      tab.focus();
      return true;
    }
    const row = all[to];
    const target = from === "head" && to === "up" ? row[0] : row[nearestX(row.map(centre), x)];
    if (!target) return false;
    anchor.current = { el: target, x };
    target.focus();
    return true;
  };

  const horizontal = (d: 1 | -1): boolean => {
    const all = stages(document);
    const active = document.activeElement;
    const from = stageOf(all, active);
    if (!from) return stayOnPage(active, d);
    if (from === "hero" || from === "pick") return across(all, from, active as HTMLElement, d);
    const row = all[from];
    const next = stepInRow(row.length, row.indexOf(active as HTMLElement), d);
    if (next !== null) row[next]?.focus();
    return true;
  };

  const opts = { enabled, first: true };
  usePadAction("pad-up", () => vertical(-1), opts);
  usePadAction("pad-down", () => vertical(1), opts);
  usePadAction("pad-left", () => horizontal(-1), opts);
  usePadAction("pad-right", () => horizontal(1), opts);
}
