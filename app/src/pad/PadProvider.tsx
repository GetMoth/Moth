import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { DIALOG_SELECTOR, FOCUSABLE } from "../shell/spatialNav";
import { useDisplay } from "../shell/display";
import { usePrefs } from "../shell/prefs";
import { useShell } from "../shell/context";
import { confirmIsEast, identify, type GlyphSet } from "./identify";
import { dispatchPad, padKeys, scrollBy, type PadEnv } from "./padActions";
import { PadContext, type LastInput, type PadInfo } from "./padContext";
import { browserPadSource, type PadSource } from "./padSource";
import { createPadState, type PadEvent, type PadSnapshot } from "./padState";
import { usePadLoop } from "./usePadLoop";

/** A pad press moves the page under a still mouse; pointer moves this soon after one are that, not the mouse. */
export const POINTER_GRACE_MS = 150;

const isPress = (e: PadEvent) => e.type === "button" && (e.kind === "press" || e.kind === "hold");

function firstFocusable(root: ParentNode | null): HTMLElement | null {
  return root?.querySelector<HTMLElement>(FOCUSABLE) ?? null;
}

function restoreTarget(remembered: HTMLElement | undefined, doc: Document): HTMLElement | null {
  const dialogs = doc.querySelectorAll<HTMLElement>(DIALOG_SELECTOR);
  const dialog = dialogs[dialogs.length - 1] ?? null;
  if (remembered?.isConnected && (!dialog || dialog.contains(remembered))) return remembered;
  return firstFocusable(dialog) ?? doc.querySelector<HTMLElement>("[data-pad-start]") ?? firstFocusable(doc.querySelector(".m-main") ?? doc.querySelector(".m-shell"));
}

export type PadProviderProps = { children: ReactNode; source?: PadSource };

/**
 * Controller input for TV and controller mode. Inert (no listeners, no loop, no attribute) when the display is not TV, so
 * the desktop keeps plain mouse and keyboard behaviour. Rationale in app/README.md, "Controller input (13d)".
 */
export function PadProvider({ children, source = browserPadSource }: PadProviderProps) {
  const { tv, deck } = useDisplay();
  const { prefs } = usePrefs();
  const shell = useShell();
  const prompts = prefs.button_prompts;

  const live = useRef(shell);
  useEffect(() => {
    live.current = shell;
  });

  const [state] = useState(() => createPadState());
  useEffect(() => {
    state.configure({
      swapAB: (id) => confirmIsEast(identify(id, prompts, deck)),
      holdable: (button) => button === "x" || (button === "view" && live.current.padBinds.has("pad-view-hold") && !live.current.keyCtx().layerOpen),
    });
  }, [state, prompts, deck]);
  const [connected, setConnected] = useState(false);
  const [padId, setPadId] = useState("");
  const [lastInput, setLastInput] = useState<LastInput>("pad");
  const input = useRef<LastInput>("pad");
  const lastPadAt = useRef(-Infinity);
  const focused = useRef<WeakRef<HTMLElement> | null>(null);

  const setInput = useCallback((next: LastInput) => {
    if (input.current === next) return;
    input.current = next;
    setLastInput(next);
  }, []);

  useEffect(() => {
    if (!tv) return;
    const el = document.documentElement;
    el.setAttribute("data-input", input.current);
    return () => el.removeAttribute("data-input");
  }, [tv, lastInput]);

  useEffect(() => {
    if (!tv) return;
    const onFocusIn = (e: FocusEvent) => {
      if (e.target instanceof HTMLElement) focused.current = new WeakRef(e.target);
    };
    const onMove = (e: PointerEvent) => {
      if (!e.movementX && !e.movementY) return;
      if (performance.now() - lastPadAt.current < POINTER_GRACE_MS) return;
      setInput("pointer");
    };
    const onKey = (e: KeyboardEvent) => {
      if (!padKeys.has(e)) setInput("pointer");
    };
    document.addEventListener("focusin", onFocusIn);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("keydown", onKey, true);
    const off = shell.layers.onRegister(() => state.swallowUntilRelease());
    return () => {
      document.removeEventListener("focusin", onFocusIn);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("keydown", onKey, true);
      off();
    };
  }, [tv, shell.layers, state, setInput]);

  const env = useMemo<PadEnv>(() => ({ ctx: () => live.current.keyCtx(), doc: document }), []);

  const onEvents = useCallback(
    (events: PadEvent[], pads: ReadonlyArray<PadSnapshot>) => {
      const from = pads.find((p) => p.index === events[0]?.pad);
      if (from) setPadId(from.id);
      for (const e of events) {
        lastPadAt.current = performance.now();
        const wasPointer = input.current === "pointer";
        setInput("pad");
        if (wasPointer) {
          restoreTarget(focused.current?.deref(), document)?.focus();
          if (isPress(e)) {
            state.swallowUntilRelease();
            continue;
          }
        }
        if (e.type === "scroll") scrollBy(e, document);
        else dispatchPad(e, env);
      }
    },
    [env, setInput, state],
  );

  const onConnected = useCallback((isConnected: boolean, pads: ReadonlyArray<PadSnapshot>) => {
    setConnected(isConnected);
    if (pads[0]) setPadId(pads[0].id);
  }, []);

  usePadLoop({ source, state, enabled: tv, onEvents, onConnected });

  const glyphs: GlyphSet = identify(padId, prompts, deck);
  const value = useMemo<PadInfo>(() => (tv ? { connected, glyphs, lastInput, active: true } : { connected: false, glyphs, lastInput: "pointer", active: false }), [tv, connected, glyphs, lastInput]);
  return <PadContext.Provider value={value}>{children}</PadContext.Provider>;
}
