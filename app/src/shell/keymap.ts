import { useEffect, useRef } from "react";
import { t } from "../i18n/t";
import { isRtl } from "../screens/rewind/player";

export const LAYER_ORDER = ["padlost", "choice", "profile", "inbox", "palette", "log", "qmenu", "shelfpick", "filters", "ci", "swap", "add", "same", "finish", "art", "place", "unmatched", "remember", "sent-report", "send-report", "shortcuts", "coming", "start", "how", "umu", "wontstart", "winsupport", "remoteplay", "gnew", "ev", "dialog", "sheet", "comingback", "game", "rewind", "onboarding"] as const;
export type LayerId = (typeof LAYER_ORDER)[number];
/** A palette, log form or other layer that outranks the prompt's dialog is left alone, and so are Rewind and onboarding, which play full screen: the prompt waits until they close. */
export function outranked(top: LayerId | null): boolean {
  return top !== null && (LAYER_ORDER.indexOf(top) < LAYER_ORDER.indexOf("dialog") || top === "rewind" || top === "onboarding");
}

export const NON_MODAL_LAYERS: ReadonlySet<LayerId> = new Set<LayerId>(["profile", "inbox", "palette", "game"]);

/**
 * What a person can do inside Rewind, named by intent rather than key. The keyboard maps keys onto these below; the TV
 * controller layer (Phase 13d) maps A to select, B to back, X to pause, the D-pad to up/down and LT/RT to jump-back/jump-forward.
 */
export type RewindAction = "next" | "prev" | "up" | "down" | "select" | "back" | "pause" | "jump-forward" | "jump-back";

/**
 * What a person can do on a first-run screen, by intent. The keyboard maps keys onto these below; the TV controller layer
 * (Phase 13d) maps A to primary (on First three that is Start), B to back, X to swap the focused pick and the shoulder to next.
 */
export type FirstRunAction = "next" | "back" | "swap" | "primary" | "skip";

/**
 * Named controller actions that pages and dialogs bind with `padBinds.register` (Phase 13d). The shell wires `back`, the page
 * change and focus movement itself; the rest do nothing until a page or later step registers a handler.
 */
export type PadAction = "back" | "pad-menu" | "pad-view" | "pad-x" | "pad-x-hold" | "pad-view-hold" | "pad-y" | "pad-up" | "pad-down" | "pad-left" | "pad-right" | "pad-lb" | "pad-rb";

/** Chapters LT and RT skip. */
export const REWIND_JUMP = 5;

export type KeyCtx = {
  paletteOpen: boolean;
  rewindOpen: boolean;
  togglePalette: () => void;
  openPalette: () => void;
  closeTopLayer: () => void;
  movePalette: (d: 1 | -1) => void;
  runPalette: () => void;
  rewind: (action: RewindAction) => void;
  firstRunOpen: boolean;
  firstRun: (action: FirstRunAction) => void;
  /** A dialog, sheet, menu or Rewind is open: page shortcuts wait. */
  layerOpen: boolean;
  /** A dialog, Rewind or similar blocks the page; popovers (inbox, avatar menu), the palette and the game card do not. */
  modalOpen: boolean;
  /** The layer Escape would close next, or null. */
  topLayer: LayerId | null;
  toggleInbox: () => void;
  /** Tonight, Library, Year: one step along. */
  page: (d: 1 | -1) => void;
  /** LT and RT: the front-most page handler's previous or next tab, row, time or page jump; false when none took it. */
  tvTab: (d: 1 | -1) => boolean;
  /** Runs the front-most handler registered for a named controller action; false when none took it. */
  pad: (action: PadAction) => boolean;
  go: (screen: "tonight" | "library" | "year" | "settings") => void;
  openLog: () => void;
  openShortcuts: () => void;
};

export type KeyBinding = {
  id: string;
  when?: (ctx: KeyCtx, typing: boolean) => boolean;
  match: (e: KeyboardEvent) => boolean;
  run: (ctx: KeyCtx, e: KeyboardEvent) => void;
  preventDefault?: boolean;
};

const plain = (e: KeyboardEvent) => !e.metaKey && !e.ctrlKey && !e.altKey;
const mod = (e: KeyboardEvent) => (e.ctrlKey || e.metaKey) && !e.altKey;
const free = (c: KeyCtx, typing: boolean) => !typing && !c.layerOpen;
const SCREEN_KEYS = { "1": "tonight", "2": "library", "3": "year", ",": "settings" } as const;

/** What the shortcuts sheet lists (Phase 12g); the bindings below are the source of truth. */
export const SHORTCUTS: ReadonlyArray<{ keys: string; label: string }> = [
  { get keys() { return t("Ctrl K  or  /"); }, get label() { return t("Search games and actions"); } },
  { keys: "Ctrl 1 · 2 · 3", get label() { return t("Plan, Library, Stats"); } },
  { keys: "Ctrl ,", get label() { return t("Settings"); } },
  { keys: "Ctrl L", get label() { return t("Log missed play"); } },
  { keys: "Ctrl Z", get label() { return t("Undo"); } },
  { get keys() { return t("← → in monthly recap"); }, get label() { return t("Previous and next slide"); } },
  { get keys() { return t("Space or X in monthly recap"); }, get label() { return t("Pause or resume"); } },
  { get keys() { return t("[ ] in monthly recap"); }, get label() { return t("Back or forward five slides"); } },
  { keys: "Esc", get label() { return t("Close what's on top"); } },
  { keys: "?", get label() { return t("This list"); } },
];
const onButton = (target: EventTarget | null) => !!(target as HTMLElement | null)?.closest?.("button, a, [role='switch'], input[type='checkbox'], input[type='radio']");
const keyIn = (...keys: string[]) => (e: KeyboardEvent) => keys.includes(e.key);

const rewindOnTop = (c: KeyCtx) => c.rewindOpen && (c.topLayer === null || c.topLayer === "rewind");
const inRewind = (c: KeyCtx, typing: boolean) => rewindOnTop(c) && !typing;
const rewindKey = (action: RewindAction, match: (e: KeyboardEvent) => boolean): KeyBinding => ({ id: `rewind-${action}`, when: inRewind, match, run: (c) => c.rewind(action), preventDefault: true });
const plainKey = (...keys: string[]) => (e: KeyboardEvent) => keys.includes(e.key) && plain(e);

const REWIND_KEYS: ReadonlyArray<KeyBinding> = [
  rewindKey("pause", (e) => (e.key === " " && !onButton(e.target)) || (e.key.toLowerCase() === "x" && plain(e))),
  rewindKey("select", (e) => e.key === "Enter" && !onButton(e.target)),
  rewindKey("back", plainKey("Backspace")),
  rewindKey("jump-forward", plainKey("]")),
  rewindKey("jump-back", plainKey("[")),
  rewindKey("next", (e) => e.key === "PageDown" || e.key === (isRtl() ? "ArrowLeft" : "ArrowRight")),
  rewindKey("prev", (e) => e.key === "PageUp" || e.key === (isRtl() ? "ArrowRight" : "ArrowLeft")),
  rewindKey("down", keyIn("ArrowDown")),
  rewindKey("up", keyIn("ArrowUp")),
];

const inFirstRun = (c: KeyCtx, typing: boolean) => c.firstRunOpen && !c.layerOpen && !typing;
const firstRunKey = (action: FirstRunAction, match: (e: KeyboardEvent) => boolean, when = inFirstRun): KeyBinding => ({ id: `firstrun-${action}`, when, match, run: (c) => c.firstRun(action), preventDefault: true });

const FIRST_RUN_KEYS: ReadonlyArray<KeyBinding> = [
  firstRunKey("primary", (e) => e.key === "Enter" && plain(e) && !onButton(e.target)),
  firstRunKey("back", keyIn("Escape"), (c) => c.firstRunOpen && !c.layerOpen),
  firstRunKey("back", plainKey("Backspace", "PageUp")),
  firstRunKey("next", plainKey("PageDown")),
  firstRunKey("swap", (e) => e.key.toLowerCase() === "x" && plain(e)),
];

const isGlobalShortcut = (e: KeyboardEvent) =>
  ((e.metaKey || e.ctrlKey) && !e.altKey && (e.key.toLowerCase() === "k" || e.key.toLowerCase() === "l" || e.key in SCREEN_KEYS)) ||
  (plain(e) && e.key === "/") ||
  (!e.ctrlKey && !e.metaKey && !e.altKey && e.key === "?");

export const KEY_TABLE: ReadonlyArray<KeyBinding> = [
  { id: "firstrun-swallow-globals", when: (c) => c.firstRunOpen, match: isGlobalShortcut, run: (_c, e) => { if (e.ctrlKey || e.metaKey) e.preventDefault(); } },
  { id: "palette-toggle", when: (c) => c.paletteOpen || !c.modalOpen, match: (e) => (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k", run: (c) => c.togglePalette(), preventDefault: true },
  ...FIRST_RUN_KEYS,
  { id: "escape", match: keyIn("Escape"), run: (c) => c.closeTopLayer() },
  { id: "palette-down", when: (c) => c.paletteOpen, match: keyIn("ArrowDown"), run: (c) => c.movePalette(1), preventDefault: true },
  { id: "palette-up", when: (c) => c.paletteOpen, match: keyIn("ArrowUp"), run: (c) => c.movePalette(-1), preventDefault: true },
  { id: "palette-run", when: (c) => c.paletteOpen, match: (e) => keyIn("Enter")(e) && !(e.target instanceof HTMLButtonElement), run: (c) => c.runPalette(), preventDefault: true },
  { id: "palette-swallow", when: (c) => c.paletteOpen, match: () => true, run: () => {} },
  ...REWIND_KEYS,
  { id: "rewind-swallow", when: rewindOnTop, match: () => true, run: () => {} },
  { id: "palette-slash", when: free, match: (e) => e.key === "/" && plain(e), run: (c) => c.openPalette(), preventDefault: true },
  { id: "go-screen", when: free, match: (e) => mod(e) && e.key in SCREEN_KEYS, run: (c, e) => c.go(SCREEN_KEYS[e.key as keyof typeof SCREEN_KEYS]), preventDefault: true },
  { id: "log-missed", when: free, match: (e) => mod(e) && e.key.toLowerCase() === "l", run: (c) => c.openLog(), preventDefault: true },
  { id: "shortcuts", when: free, match: (e) => e.key === "?" && !e.ctrlKey && !e.metaKey && !e.altKey, run: (c) => c.openShortcuts(), preventDefault: true },
];

const NON_TEXT_INPUTS = new Set(["checkbox", "radio", "button", "submit", "reset", "range", "color", "file", "image"]);

export function isTyping(target: EventTarget | null): boolean {
  const t = target as HTMLElement | null;
  if (t && t.tagName === "INPUT") return !NON_TEXT_INPUTS.has((t as HTMLInputElement).type);
  return !!t && ( t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable);
}

export function dispatchKey(e: KeyboardEvent, ctx: KeyCtx, table: ReadonlyArray<KeyBinding> = KEY_TABLE): string | null {
  if (e.isComposing || e.keyCode === 229) return null;
  const typing = isTyping(e.target);
  for (const b of table) {
    if (b.when && !b.when(ctx, typing)) continue;
    if (!b.match(e)) continue;
    if (b.preventDefault) e.preventDefault();
    b.run(ctx, e);
    return b.id;
  }
  return null;
}

export function useKeyMap(getCtx: () => KeyCtx, enabled = true) {
  const ref = useRef(getCtx);
  useEffect(() => {
    ref.current = getCtx;
  });
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      dispatchKey(e, ref.current());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [enabled]);
}
