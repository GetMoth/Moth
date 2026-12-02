import { pickNext, type Box, type Dir } from "./tv";

export const FOCUSABLE = 'button:not([disabled]),a[href],input:not([type="hidden"]),select,summary,[tabindex]:not([tabindex="-1"])';

const TOGGLE_INPUTS = new Set(["checkbox", "radio"]);

export function arrowBelongsToField(tag: string | undefined, inputType: string | undefined, dir: Dir): boolean {
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag !== "INPUT" || dir[0] === 0) return false;
  return !TOGGLE_INPUTS.has(inputType ?? "");
}

function isVisible(el: HTMLElement): boolean {
  const fold = el.closest("details:not([open])");
  if (fold && !(el.tagName === "SUMMARY" && el.parentElement === fold)) return false;
  const r = el.getBoundingClientRect();
  return r.width > 4 && r.height > 4 && getComputedStyle(el).visibility !== "hidden";
}

function boxOf(el: HTMLElement): Box {
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.top, w: r.width, h: r.height };
}

export function focusables(scope: HTMLElement): HTMLElement[] {
  return Array.from(scope.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => isVisible(el) && !el.closest("[data-pad-skip]"));
}

export function focusIsOutside(scope: HTMLElement, active: HTMLElement | null): boolean {
  return !active || !scope.contains(active) || active === document.body;
}

export function pickElement(els: HTMLElement[], active: HTMLElement, dir: Dir): HTMLElement | undefined {
  const others = els.filter((el) => el !== active);
  const i = pickNext(boxOf(active), others.map(boxOf), dir);
  return others[i];
}

export type MoveOptions = { leaveFields?: boolean };

export const DIALOG_SELECTOR = '[role="dialog"], [role="alertdialog"]';

/** The newest dialog is the last one in the document: it opened after the others. */
function scopeOf(scopeRoot: HTMLElement): HTMLElement {
  const dialogs = scopeRoot.ownerDocument.querySelectorAll<HTMLElement>(DIALOG_SELECTOR);
  return dialogs[dialogs.length - 1] ?? scopeRoot;
}

/** `leaveFields`: a controller cannot move a caret, so left and right leave a text box too (up and down always did). */
export function moveFocus(scopeRoot: HTMLElement, dir: Dir, options: MoveOptions = {}): boolean {
  const active = document.activeElement as HTMLElement | null;
  const fieldDir: Dir = options.leaveFields ? [0, 1] : dir;
  if (arrowBelongsToField(active?.tagName, (active as HTMLInputElement | null)?.type, fieldDir)) return false;
  if (document.querySelector('[data-spatial="off"]')) return false;
  const scope = scopeOf(scopeRoot);
  const els = focusables(scope);
  if (els.length === 0) return false;
  if (focusIsOutside(scope, active)) els[0]?.focus();
  else pickElement(els, active!, dir)?.focus();
  return true;
}
