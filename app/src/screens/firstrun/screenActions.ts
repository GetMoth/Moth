import { createContext, useContext, useEffect, useRef } from "react";

/** What a first-run screen can do beyond going forward and back: its own primary action and swapping a pick. */
export type ScreenActions = { primary?: () => void; swap?: (from: Element | null) => void; skip?: () => void };

export type ScreenActionsHost = { register: (actions: ScreenActions) => () => void };

export const ScreenActionsContext = createContext<ScreenActionsHost | null>(null);

/** A screen hands over its actions while it is on screen; the keymap's firstrun-primary and firstrun-swap reach them. */
export function useScreenActions(actions: ScreenActions) {
  const host = useContext(ScreenActionsContext);
  const latest = useRef(actions);
  useEffect(() => {
    latest.current = actions;
  });
  useEffect(() => host?.register({ primary: () => latest.current.primary?.(), swap: (from) => latest.current.swap?.(from), skip: () => latest.current.skip?.() }), [host]);
}
