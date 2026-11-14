import { useContext, useEffect } from "react";
import { ApiContext } from "../api/context";
import type { PlatformHints } from "../bindings/PlatformHints";

/** `on_battery` can change while Moth runs, so the hints are asked again this often and whenever the window is shown. */
export const BATTERY_RECHECK_MS = 60_000;

/** On a Steam Deck (game mode or not) running on its battery, with Effects on Auto. An explicit Full, Balanced or Lite is the person's call and wins. */
export function swarmsOffOnBattery(hints: PlatformHints | null, effects: string): boolean {
  return effects === "auto" && !!hints && hints.deck && hints.on_battery === true;
}

/** Keeps `data-power="battery"` on `<html>` while `swarmsOffOnBattery` holds. The swarm canvases read it (`usePowerSaving`); CSS glows do not. */
export function useBatteryPower(effects: string, el: HTMLElement = document.documentElement) {
  const api = useContext(ApiContext);
  useEffect(() => {
    if (!api || effects !== "auto") {
      el.removeAttribute("data-power");
      return;
    }
    let live = true;
    const check = () => {
      api.getPlatformHints().then(
        (h) => {
          if (!live) return;
          if (swarmsOffOnBattery(h, effects)) el.setAttribute("data-power", "battery");
          else el.removeAttribute("data-power");
        },
        () => undefined,
      );
    };
    check();
    const timer = setInterval(check, BATTERY_RECHECK_MS);
    const onShown = () => {
      if (!document.hidden) check();
    };
    window.addEventListener("focus", onShown);
    document.addEventListener("visibilitychange", onShown);
    return () => {
      live = false;
      clearInterval(timer);
      window.removeEventListener("focus", onShown);
      document.removeEventListener("visibilitychange", onShown);
      el.removeAttribute("data-power");
    };
  }, [api, effects, el]);
}
