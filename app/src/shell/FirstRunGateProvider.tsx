import { useMemo, useState, type ReactNode } from "react";
import { GateContext } from "./firstRunGate";

export function FirstRunGateProvider({ initial = false, children }: { initial?: boolean; children: ReactNode }) {
  const [active, setActive] = useState(initial);
  const value = useMemo(() => ({ active, setActive }), [active]);
  return <GateContext.Provider value={value}>{children}</GateContext.Provider>;
}
