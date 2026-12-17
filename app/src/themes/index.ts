import { useSyncExternalStore } from "react";
import { usePrefs } from "../shell/prefs";
import { night } from "./night";
import type { ThemeSpec } from "./types";

export type { Backdrop, EffectId, ThemeSpec } from "./types";

export const THEMES: Readonly<Record<string, ThemeSpec>> = { night };

export const DEFAULT_THEME = night;

export function themeSpec(id: string | undefined | null): ThemeSpec {
  return (id && THEMES[id]) || DEFAULT_THEME;
}

const listeners = new Set<() => void>();
let version = 0;

/** Called when a pack is registered or removed, so a theme whose pack arrived after the page drew shows at once. */
export function themesChanged(): void {
  version++;
  listeners.forEach((l) => l());
}

function subscribe(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}

/** The chosen theme, for components; follows packs as they are registered. */
export function useThemeSpec(): ThemeSpec {
  useSyncExternalStore(subscribe, () => version, () => 0);
  return themeSpec(usePrefs().prefs.theme);
}

/** The theme on the page, for canvas code that picks colours when particles spawn. */
export function pageTheme(): ThemeSpec {
  return themeSpec(typeof document === "undefined" ? null : document.documentElement.dataset.theme);
}
