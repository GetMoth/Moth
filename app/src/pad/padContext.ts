import { createContext, useContext } from "react";
import type { GlyphSet } from "./identify";

export type LastInput = "pad" | "pointer";

export type PadInfo = {
  connected: boolean;
  glyphs: GlyphSet;
  lastInput: LastInput;
  /** The pad layer is acting: only in TV and controller mode. */
  active: boolean;
};

export const PadContext = createContext<PadInfo>({ connected: false, glyphs: "xbox", lastInput: "pointer", active: false });

export function usePad(): PadInfo {
  return useContext(PadContext);
}
