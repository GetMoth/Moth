import { createContext, useContext } from "react";
import type { DisplayPrefs } from "../bindings/DisplayPrefs";
import { setShowCovers } from "../components/coverImage";

export const DEFAULT_PREFS: DisplayPrefs = { reduce_motion: false, screen: "auto", theme: "night", text_scale: 1, high_contrast: false, show_covers: true, lit_by_play: true, effects: "auto", button_prompts: "auto" };

export type PrefsApi = { prefs: DisplayPrefs; setPrefs: (next: DisplayPrefs) => void };

export const PrefsContext = createContext<PrefsApi>({ prefs: DEFAULT_PREFS, setPrefs: () => {} });

export function usePrefs(): PrefsApi {
  return useContext(PrefsContext);
}

function setFlag(el: HTMLElement, name: string, value: string | null) {
  if (value === null) el.removeAttribute(name);
  else el.setAttribute(name, value);
}

/** Restyles the whole app from the settings that do so; the zoom is the DisplayProvider's, because TV mode scales it too. */
export function applyDisplayPrefs(prefs: DisplayPrefs, el: HTMLElement = document.documentElement) {
  setFlag(el, "data-theme", prefs.theme === "night" ? null : prefs.theme);
  setFlag(el, "data-motion", prefs.reduce_motion ? "reduce" : null);
  setFlag(el, "data-a11y", prefs.high_contrast ? "hc" : null);
  setFlag(el, "data-lit", prefs.lit_by_play ? null : "off");
  if (prefs.effects !== "auto") setFlag(el, "data-perf", prefs.effects);
  setShowCovers(prefs.show_covers);
}

export function displayMode(screen: string): "auto" | "tv" | "desktop" {
  return screen === "tv" || screen === "desktop" ? screen : "auto";
}
