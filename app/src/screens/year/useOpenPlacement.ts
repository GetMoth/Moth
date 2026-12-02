import { useCallback } from "react";
import { useShell } from "../../shell/context";

/** Opens the Needs-you placement dialog for a sync group, the way the inbox item does. */
export function useOpenPlacement() {
  const { openDialog } = useShell();
  return useCallback((group: string) => openDialog({ kind: "place", group }), [openDialog]);
}
