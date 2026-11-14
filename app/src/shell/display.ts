import { createContext, useContext } from "react";
import type { DisplayMode } from "./tv";

export type Display = { mode: DisplayMode; setMode: (mode: DisplayMode) => void; tv: boolean; deck: boolean };

export const DisplayContext = createContext<Display>({ mode: "auto", setMode: () => {}, tv: false, deck: false });

export function useDisplay(): Display {
  return useContext(DisplayContext);
}
