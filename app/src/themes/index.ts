import { usePrefs } from "../shell/prefs";
import { night } from "./night";
import type { ThemeSpec } from "./types";

export type { Backdrop, EffectId, ThemeSpec } from "./types";

export const THEMES: Readonly<Record<string, ThemeSpec>> = { night };

export const DEFAULT_THEME = night;

export function themeSpec(id: string | undefined | null): ThemeSpec {
  return (id && THEMES[id]) || DEFAULT_THEME;
}

/** The chosen theme, for components. */
export function useThemeSpec(): ThemeSpec {
  return themeSpec(usePrefs().prefs.theme);
}

/** The theme on the page, for canvas code that picks colours when particles spawn. */
export function pageTheme(): ThemeSpec {
  return themeSpec(typeof document === "undefined" ? null : document.documentElement.dataset.theme);
}
