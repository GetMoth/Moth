import { useCallback, useMemo } from "react";
import { useApi } from "../api";
import { messageOf } from "../api/errors";
import type { SyncFailureView } from "../bindings/SyncFailureView";
import type { SyncFixAction } from "../bindings/SyncFixAction";
import { useToast } from "../components/toast-context";
import { wantSection } from "../screens/settings/target";
import { useShell } from "./context";

const ICON: Record<SyncFixAction, string> = { pick_folder: "folder-open", ask_resend: "arrow-counter-clockwise", pair_again: "link", sync_again: "arrows-clockwise", sign_in: "sign-in" };

/** Runs one sync problem's next step, the same from Notifications and from Sync status; a step that fails says why in a toast. */
export function useSyncFix(onPair?: () => void) {
  const api = useApi();
  const toast = useToast();
  const { go, bumpRevision } = useShell();
  const run = useCallback(
    (f: SyncFailureView) => {
      const fix = f.fix;
      if (!fix) return;
      const done = (p: Promise<unknown>) => p.then(bumpRevision, (e: unknown) => toast(messageOf(e)));
      switch (fix.action) {
        case "pick_folder":
          void done(api.pickSyncFolder());
          break;
        case "ask_resend":
          if (f.device) void done(api.askSyncResend(f.device).then((sentence) => toast(sentence)));
          break;
        case "sync_again":
          void done(api.syncDevicesNow());
          break;
        case "sign_in":
          void done(api.connectDrive());
          break;
        case "pair_again":
          if (onPair) onPair();
          else {
            wantSection("pair");
            go("settings");
          }
          break;
      }
    },
    [api, toast, go, bumpRevision, onPair],
  );
  return useMemo(() => ({ run, icon: (f: SyncFailureView) => (f.fix ? ICON[f.fix.action] : undefined) }), [run]);
}
