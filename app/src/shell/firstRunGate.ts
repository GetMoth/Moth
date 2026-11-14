import { createContext, useContext } from "react";

export type Gate = { active: boolean; setActive: (on: boolean) => void };

export const GateContext = createContext<Gate>({ active: false, setActive: () => {} });

/** Whether first run is on screen. The sync prompts (arrivals, fill hours) wait for it to end instead of opening over it. */
export function useFirstRunGate(): Gate {
  return useContext(GateContext);
}
