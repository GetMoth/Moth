import { useContext, useEffect, useRef } from "react";
import { ShellContext } from "../shell/context";
import { useDisplay } from "../shell/display";
import type { PadAction } from "../shell/keymap";

export type PadActionOptions = {
  enabled?: boolean;
  /** Answer even while a dialog or sheet is open (Undo does). */
  overLayers?: boolean;
  first?: boolean;
};

/** A page's handler for a named controller action. Inert outside TV mode, and while a layer is open unless `overLayers`.
 *  Return false to let the next handler (or the default) answer. */
export function usePadAction(action: PadAction, handler: () => boolean | void, { enabled = true, overLayers = false, first = false }: PadActionOptions = {}) {
  const shell = useContext(ShellContext);
  const padBinds = shell?.padBinds;
  const keyCtx = shell?.keyCtx;
  const { tv } = useDisplay();
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(() => {
    if (!tv || !enabled || !padBinds || !keyCtx) return;
    return padBinds.register(action, () => {
      if (!overLayers && keyCtx().layerOpen) return false;
      return latest.current();
    }, first);
  }, [padBinds, keyCtx, tv, enabled, action, overLayers, first]);
}

/** LT and RT on a page: -1 is less or previous, 1 is more or next. `overLayers` answers while a sheet is open (the game card's sections do). */
export function usePadTabs(handler: (d: 1 | -1) => boolean | void, enabled = true, overLayers = false) {
  const shell = useContext(ShellContext);
  const tvTabs = shell?.tvTabs;
  const keyCtx = shell?.keyCtx;
  const { tv } = useDisplay();
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(() => {
    if (!tv || !enabled || !tvTabs || !keyCtx) return;
    return tvTabs.register((d) => (!overLayers && keyCtx().layerOpen ? false : latest.current(d)));
  }, [tvTabs, keyCtx, tv, enabled, overLayers]);
}
