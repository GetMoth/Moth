import { useThemeSpec } from "../themes";
import type { MarkPalette } from "./markSprites";

/** The lamp colour the canvas effects draw with, as "r,g,b", for the chosen theme. */
export function useGlowRgb(): string {
  return useThemeSpec().glow;
}

/** The colour of drifting specks for the chosen theme. */
export function useSpeckColor(): string {
  return useThemeSpec().speck;
}

/** The dot-built Moth mark's colours for the current theme. */
export function useMarkPalette(): MarkPalette {
  return useThemeSpec().mark;
}
