import { useContext, useEffect } from "react";
import { ShellContext } from "../shell/context";
import type { PromptButton } from "./prompts";

/** Changes one button's label on the bar (or adds it) while `enabled`: the repair banner owns View, the tracking toast owns View and X. */
export function usePromptPatch(key: string, button: PromptButton, label: string, enabled: boolean, overLayers = false) {
  const registry = useContext(ShellContext)?.prompts;
  useEffect(() => {
    registry?.patch(key, enabled ? { button, label } : null, overLayers);
    return () => registry?.patch(key, null);
  }, [registry, key, button, label, enabled, overLayers]);
}
