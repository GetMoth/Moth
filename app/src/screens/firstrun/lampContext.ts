import { createContext, useContext } from "react";
import type { FirstRunLamp } from "../../bindings/FirstRunLamp";

export type LampState = { lamp: FirstRunLamp | null; busy: boolean; retry: (scope: string) => void };

export const LampContext = createContext<LampState>({ lamp: null, busy: false, retry: () => undefined });

export const useLamp = (): LampState => useContext(LampContext);
