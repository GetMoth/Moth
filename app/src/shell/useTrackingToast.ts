import { useEffect, useRef } from "react";
import { useApi } from "../api";
import { messageOf } from "../api/errors";
import { useToast, useToastAction } from "../components/toast-context";
import { useShell } from "./context";
import { useLiveLoad } from "./liveState";
import { usePadAction } from "../pad/usePadAction";
import { t } from "../i18n/t";

export const TRACKING_TOAST_MS = 5000;
const FRESH_SECS = 30;

/** A detected session that just began says so for five seconds. Undo stops it; "Not this game" opens the Swap list with the session still running. */
export function useTrackingToast() {
  const api = useApi();
  const toast = useToast();
  const { openDialog } = useShell();
  const load = useLiveLoad();
  const seen = useRef<string | null>(null);
  const live = load.kind === "ready" ? load.status.live : null;
  const key = live ? `${live.appid}@${live.start}` : null;
  const fresh = !!live && live.source === "detected" && live.played_secs < FRESH_SECS;
  const name = live?.name;

  useEffect(() => {
    if (!key) {
      seen.current = null;
      return;
    }
    if (seen.current === null) {
      seen.current = key;
      if (!fresh) return;
    } else if (seen.current === key) return;
    else seen.current = key;
    if (!fresh) return;
    toast(t("Recording {}", name ?? ""), {
      ms: TRACKING_TOAST_MS,
      undo: () => void api.liveStop().catch((e: unknown) => toast(messageOf(e))),
      action: { label: t("Not this game"), run: () => openDialog({ kind: "swap" }) },
    });
  }, [key, fresh, name, api, toast, openDialog]);

  const run = useToastAction();
  usePadAction("pad-x", () => run(), { overLayers: true, first: true });
}
