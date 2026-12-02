import type { Dir } from "../shell/tv";
import type { KeyCtx, PadAction, RewindAction } from "../shell/keymap";
import { inSlideControl, moveInSlide } from "../screens/rewind/slideFocus";
import { DIALOG_SELECTOR, moveFocus } from "../shell/spatialNav";
import type { PadButton, PadEvent, PadKind } from "./padState";
import { isRtl } from "../screens/rewind/player";

export type ButtonEvent = Extract<PadEvent, { type: "button" }>;
export type ScrollEvent = Extract<PadEvent, { type: "scroll" }>;

/** Keydowns this layer dispatched itself, so the mixed-input logic can tell them from a real keyboard. */
export const padKeys = new WeakSet<Event>();

const DIRS: Readonly<Record<string, Dir>> = { up: [0, -1], down: [0, 1], left: [-1, 0], right: [1, 0] };

export type PadEnv = {
  ctx: () => KeyCtx;
  doc: Document;
};

export type PadBinding = {
  id: string;
  when?: (c: KeyCtx, env: PadEnv) => boolean;
  match: (e: ButtonEvent) => boolean;
  run: (c: KeyCtx, e: ButtonEvent, env: PadEnv) => void;
};

const is = (buttons: ReadonlyArray<PadButton>, ...kinds: PadKind[]) => (e: ButtonEvent) => buttons.includes(e.button) && kinds.includes(e.kind);
const pressed = (...buttons: PadButton[]) => is(buttons, "press");
const stepped = (...buttons: PadButton[]) => is(buttons, "press", "repeat");

function onButton(el: Element | null): boolean {
  return !!el?.closest?.("button, a, [role='switch'], input[type='checkbox'], input[type='radio']");
}

function onField(el: Element | null): boolean {
  return !!el?.closest?.("input:not([type='checkbox']):not([type='radio']), textarea");
}

export function pressActive(env: PadEnv) {
  const el = env.doc.activeElement;
  if (el && el !== env.doc.body && "click" in el) (el as HTMLElement).click();
}

export function escape(env: PadEnv) {
  const target = env.doc.activeElement ?? env.doc.body;
  const e = new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true });
  padKeys.add(e);
  target.dispatchEvent(e);
}

function focusRoot(doc: Document): HTMLElement {
  return doc.querySelector(DIALOG_SELECTOR) ? doc.body : (doc.querySelector<HTMLElement>(".m-shell") ?? doc.body);
}

function move(c: KeyCtx, e: ButtonEvent, env: PadEnv) {
  const dir = DIRS[e.button];
  if (!dir || c.pad(`pad-${e.button}` as PadAction)) return;
  moveFocus(focusRoot(env.doc), dir, { leaveFields: true });
}

const MOVES = stepped("up", "down", "left", "right");
const swallowAll = () => true;

const rewindKey = (id: string, match: (e: ButtonEvent) => boolean, action: RewindAction | "click"): PadBinding => ({
  id: `rewind-${id}`,
  when: (c) => c.topLayer === "rewind",
  match,
  run: (c, _e, env) => (action === "click" ? (onButton(env.doc.activeElement) ? pressActive(env) : c.rewind("select")) : c.rewind(action)),
});

const REWIND: ReadonlyArray<PadBinding> = [
  {
    id: "rewind-slide-move",
    when: (c, env) => c.topLayer === "rewind" && inSlideControl(env.doc),
    match: MOVES,
    run: (_c, e, env) => void moveInSlide(env.doc, DIRS[e.button]!),
  },
  rewindKey("select", pressed("a"), "click"),
  rewindKey("pause", pressed("x"), "pause"),
  rewindKey("down", stepped("down"), "down"),
  rewindKey("up", stepped("up"), "up"),
  rewindKey("next", (e) => (e.kind === "press" || e.kind === "repeat") && (e.button === (isRtl() ? "left" : "right") || e.button === "rb"), "next"),
  rewindKey("prev", (e) => (e.kind === "press" || e.kind === "repeat") && (e.button === (isRtl() ? "right" : "left") || e.button === "lb"), "prev"),
  rewindKey("jump-forward", stepped("rt"), "jump-forward"),
  rewindKey("jump-back", stepped("lt"), "jump-back"),
  { id: "rewind-close", when: (c) => c.topLayer === "rewind", match: pressed("b"), run: (_c, _e, env) => escape(env) },
  { id: "rewind-swallow", when: (c) => c.topLayer === "rewind", match: swallowAll, run: () => {} },
];

const PAD_LOST: ReadonlyArray<PadBinding> = [
  { id: "padlost-dismiss", when: (c) => c.topLayer === "padlost", match: swallowAll, run: (_c, e, env) => void (e.kind === "press" && escape(env)) },
];

const inFirstRun = (c: KeyCtx) => c.firstRunOpen && !c.layerOpen;
const firstRun = (id: string, match: (e: ButtonEvent) => boolean, run: PadBinding["run"]): PadBinding => ({ id: `firstrun-${id}`, when: inFirstRun, match, run });

const FIRST_RUN: ReadonlyArray<PadBinding> = [
  firstRun("primary", pressed("a"), (c, _e, env) => (onButton(env.doc.activeElement) || onField(env.doc.activeElement) ? pressActive(env) : c.firstRun("primary"))),
  firstRun("back", pressed("b", "lb"), (c) => c.firstRun("back")),
  firstRun("next", pressed("rb"), (c) => c.firstRun("next")),
  firstRun("swap", pressed("x"), (c) => c.firstRun("swap")),
  firstRun("skip", pressed("y"), (c) => c.firstRun("skip")),
  firstRun("move", MOVES, move),
  firstRun("page-buttons-idle", (e) => e.button === "menu" || e.button === "view" || e.button === "lt" || e.button === "rt", () => {}),
];

const inPalette = (c: KeyCtx) => c.paletteOpen && c.topLayer === "palette";

const PALETTE: ReadonlyArray<PadBinding> = [
  { id: "palette-down", when: inPalette, match: stepped("down"), run: (c) => c.movePalette(1) },
  { id: "palette-up", when: inPalette, match: stepped("up"), run: (c) => c.movePalette(-1) },
  { id: "palette-run", when: inPalette, match: pressed("a"), run: (c) => c.runPalette() },
  { id: "palette-close", when: inPalette, match: pressed("b"), run: (_c, _e, env) => escape(env) },
  { id: "palette-search", when: inPalette, match: pressed("y"), run: (c) => void c.pad("pad-y") },
  { id: "palette-menu", when: inPalette, match: pressed("menu"), run: (c) => c.togglePalette() },
  { id: "palette-swallow", when: inPalette, match: swallowAll, run: () => {} },
];

const layerOpen = (c: KeyCtx) => c.layerOpen;
const free = (c: KeyCtx) => !c.layerOpen;
const onCard = (c: KeyCtx) => c.topLayer === "game";

export const PAD_TABLE: ReadonlyArray<PadBinding> = [
  ...PAD_LOST,
  ...REWIND,
  ...FIRST_RUN,
  ...PALETTE,
  { id: "move", match: MOVES, run: move },
  { id: "select", match: pressed("a"), run: (_c, _e, env) => pressActive(env) },
  { id: "back-layer", when: layerOpen, match: pressed("b"), run: (_c, _e, env) => escape(env) },
  { id: "back-page", when: free, match: pressed("b"), run: (c, _e, env) => void (c.pad("back") || escape(env)) },
  { id: "inbox-close", when: (c) => c.topLayer === "inbox", match: pressed("view"), run: (c) => c.toggleInbox() },
  { id: "view-hold", match: is(["view"], "hold"), run: (c) => void c.pad("pad-view-hold") },
  { id: "view-page", match: pressed("view"), run: (c) => void (c.pad("pad-view") || (free(c) && c.toggleInbox())) },
  { id: "menu-page", match: pressed("menu"), run: (c) => void (c.pad("pad-menu") || (free(c) && c.openPalette())) },
  { id: "tab-prev", match: stepped("lt"), run: (c) => void c.tvTab(-1) },
  { id: "tab-next", match: stepped("rt"), run: (c) => void c.tvTab(1) },
  { id: "card-tab-prev", when: onCard, match: stepped("lb"), run: (c) => void c.tvTab(-1) },
  { id: "card-tab-next", when: onCard, match: stepped("rb"), run: (c) => void c.tvTab(1) },
  { id: "page-prev", when: free, match: pressed("lb"), run: (c) => void (c.pad("pad-lb") || c.page(-1)) },
  { id: "page-next", when: free, match: pressed("rb"), run: (c) => void (c.pad("pad-rb") || c.page(1)) },
  { id: "x", match: pressed("x"), run: (c) => void c.pad("pad-x") },
  { id: "x-hold", match: is(["x"], "hold"), run: (c) => void c.pad("pad-x-hold") },
  {
    id: "y",
    match: pressed("y"),
    run: (c) => {
      if (!c.pad("pad-y") && free(c) && !c.firstRunOpen) c.openLog();
    },
  },
];

/** Runs the first binding that takes the event; returns its id. */
export function dispatchPad(e: ButtonEvent, env: PadEnv, table: ReadonlyArray<PadBinding> = PAD_TABLE): string | null {
  const c = env.ctx();
  for (const b of table) {
    if (b.when && !b.when(c, env)) continue;
    if (!b.match(e)) continue;
    b.run(c, e, env);
    return b.id;
  }
  return null;
}

const SCROLL_PX_PER_MS = 1.4;

function scrollable(el: HTMLElement | null): el is HTMLElement {
  if (!el) return false;
  return /auto|scroll/.test(getComputedStyle(el).overflowY) && el.scrollHeight > el.clientHeight;
}

function scrollTarget(doc: Document): HTMLElement | null {
  const dialogs = doc.querySelectorAll<HTMLElement>(DIALOG_SELECTOR);
  const dialog = dialogs[dialogs.length - 1];
  const candidates = dialog ? [dialog.querySelector<HTMLElement>(".dialog-body"), dialog] : [doc.querySelector<HTMLElement>(".m-main")];
  return candidates.find(scrollable) ?? null;
}

const STICK_STEP_MS = 170;
const STICK_PUSH = 0.55;
let stickWait = 0;

/** A dialog that marks `data-stick-focus` (the Deck's code keypad) gets the right stick as focus movement, one step per push and per beat. */
function stickMovesFocus(e: ScrollEvent, doc: Document): boolean {
  const dialogs = doc.querySelectorAll<HTMLElement>(DIALOG_SELECTOR);
  const dialog = dialogs[dialogs.length - 1];
  if (!dialog?.querySelector("[data-stick-focus]")) return false;
  const horizontal = Math.abs(e.x) >= Math.abs(e.y);
  const push = horizontal ? e.x : e.y;
  if (Math.abs(push) < STICK_PUSH) {
    stickWait = 0;
    return true;
  }
  stickWait -= e.dt;
  if (stickWait > 0) return true;
  stickWait = STICK_STEP_MS;
  const dir: Dir = horizontal ? [push > 0 ? 1 : -1, 0] : [0, push > 0 ? 1 : -1];
  moveFocus(doc.body, dir, { leaveFields: true });
  return true;
}

/** The right stick scrolls the dialog body or `.m-main` when either scrolls itself, else the page, in proportion to the push and the frame time. */
export function scrollBy(e: ScrollEvent, doc: Document) {
  if (stickMovesFocus(e, doc)) return;
  const dy = e.y * e.dt * SCROLL_PX_PER_MS;
  const dx = e.x * e.dt * SCROLL_PX_PER_MS;
  if (dx === 0 && dy === 0) return;
  const el = scrollTarget(doc);
  if (el) {
    el.scrollTop += dy;
    el.scrollLeft += dx;
  } else if (!doc.querySelector(DIALOG_SELECTOR)) {
    doc.defaultView?.scrollBy(dx, dy);
  }
}
