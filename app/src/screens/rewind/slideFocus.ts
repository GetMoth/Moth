import { focusables, pickElement } from "../../shell/spatialNav";
import type { Dir } from "../../shell/tv";

const STAGE = ".rw-stage";

function stageOf(doc: Document): HTMLElement | null {
  return doc.querySelector<HTMLElement>(STAGE);
}

/** True when the pad's focus sits on a control inside the slide (not on the frame or the top bar). */
export function inSlideControl(doc: Document): boolean {
  const active = doc.activeElement as HTMLElement | null;
  const stage = stageOf(doc);
  return !!active && !!stage && active !== stage && stage.contains(active);
}

/** Enter the slide's controls from the frame; false when the slide has none. */
export function enterSlide(doc: Document): boolean {
  const stage = stageOf(doc);
  const first = stage && focusables(stage)[0];
  if (!first) return false;
  first.focus();
  return true;
}

/**
 * Move between the slide's controls. Leaving upward hands focus back to the frame so the pad
 * drives the chapters again; any other edge keeps focus where it is.
 */
export function moveInSlide(doc: Document, dir: Dir): boolean {
  const stage = stageOf(doc);
  const active = doc.activeElement as HTMLElement | null;
  if (!stage || !active || !inSlideControl(doc)) return false;
  const next = pickElement(focusables(stage), active, dir);
  if (next) next.focus();
  else if (dir[1] < 0) doc.querySelector<HTMLElement>('.rw[role="dialog"]')?.focus();
  return true;
}
