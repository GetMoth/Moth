import { useCallback } from "react";
import { wantSection } from "../screens/settings/target";
import { useShell } from "./context";

let wanted = false;
const listeners = new Set<() => void>();

/** Asks Settings > Help & about to start the install; a row that is already open hears it at once. */
export function requestInstall() {
  wanted = true;
  listeners.forEach((l) => l());
}

export function takeInstallRequest(): boolean {
  const was = wanted;
  wanted = false;
  return was;
}

export function onInstallRequest(cb: () => void): () => void {
  listeners.add(cb);
  return () => void listeners.delete(cb);
}

/** Update on a failed install: go to Settings > Help & about and install again there. */
export function useRetryUpdate(): () => void {
  const { go } = useShell();
  return useCallback(() => {
    wantSection("about");
    go("settings", { tab: "about" });
    requestInstall();
  }, [go]);
}
